//! M3U8 多线程下载器 - Rust 版本
//!
//! 基于 cat-catch 扩展的下载逻辑，使用 Rust 实现高性能的 M3U8 下载和处理工具
//!
//! 功能：
//! - 解析 M3U8 播放列表
//! - 多线程下载 TS 切片
//! - 支持加密内容解密
//! - 支持自定义请求头
//! - 合并 TS 切片为最终视频文件
//! - 可选集成 FFmpeg 进行转码
//!
//! 依赖：
//! - reqwest (HTTP 客户端)
//! - tokio (异步运行时)
//! - regex (正则表达式)
//! - aes (加密)
//! - base64 (编码)
//!
//! 编译：rustc m3u8_downloader.rs -o m3u8_downloader (需要添加依赖到 Cargo.toml)

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Write, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, header};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use regex::Regex;
use base64::{Engine as _, engine::general_purpose};
use aes::Aes128;
use block_modes::{BlockMode, Cbc, block_padding::Pkcs7};
use chrono::prelude::*;

// 类型别名
type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// M3U8 解析器
#[derive(Debug, Clone)]
struct M3U8Parser {
    base_url: String,
    segments: Vec<Segment>,
    keys: HashMap<String, Vec<u8>>,
    init_segment: Option<String>,
    version: Option<u32>,
    target_duration: Option<f64>,
    media_sequence: u32,
    is_live: bool,
    encryption_method: Option<String>,
    key_uri: Option<String>,
    key_iv: Option<String>,
}

#[derive(Debug, Clone)]
struct Segment {
    url: String,
    duration: f64,
    discontinuity: bool,
}

impl M3U8Parser {
    fn new(base_url: String) -> Self {
        Self {
            base_url,
            segments: Vec::new(),
            keys: HashMap::new(),
            init_segment: None,
            version: None,
            target_duration: None,
            media_sequence: 0,
            is_live: false,
            encryption_method: None,
            key_uri: None,
            key_iv: None,
        }
    }

    fn parse(&mut self, content: &str) -> Result<()> {
        let lines: Vec<&str> = content.lines().collect();
        if lines.is_empty() || lines[0] != "#EXTM3U" {
            return Err("无效的 M3U8 文件".into());
        }

        let mut current_segment = Segment {
            url: String::new(),
            duration: 0.0,
            discontinuity: false,
        };
        let mut has_segment_data = false;

        for line in lines {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }

            if line.starts_with("#EXT-X-VERSION:") {
                self.version = line.split(':').nth(1).and_then(|s| s.parse().ok());
            } else if line.starts_with("#EXT-X-TARGETDURATION:") {
                self.target_duration = line.split(':').nth(1).and_then(|s| s.parse().ok());
            } else if line.starts_with("#EXT-X-MEDIA-SEQUENCE:") {
                self.media_sequence = line.split(':').nth(1).and_then(|s| s.parse()).unwrap_or(0);
            } else if line.starts_with("#EXT-X-PLAYLIST-TYPE:") {
                let playlist_type = line.split(':').nth(1).unwrap_or("");
                self.is_live = playlist_type == "EVENT";
            } else if line.starts_with("#EXT-X-KEY:") {
                // 解析加密信息
                let re = Regex::new(r#"([A-Z]+)="([^"]*)""#).unwrap();
                for caps in re.captures_iter(line) {
                    let key = caps.get(1).unwrap().as_str();
                    let value = caps.get(2).unwrap().as_str();
                    
                    match key {
                        "METHOD" => {
                            if value != "NONE" {
                                self.encryption_method = Some(value.to_string());
                            }
                        }
                        "URI" => self.key_uri = Some(value.to_string()),
                        "IV" => self.key_iv = Some(value.to_string()),
                        _ => {}
                    }
                }
            } else if line.starts_with("#EXT-X-MAP:") {
                // 初始化段
                if let Some(uri) = Self::extract_uri(line) {
                    self.init_segment = Some(uri);
                }
            } else if line.starts_with("#EXTINF:") {
                // 时长信息
                if let Some(duration_str) = line.split(':').nth(1) {
                    if let Some(duration_part) = duration_str.split(',').next() {
                        if let Ok(duration) = duration_part.parse::<f64>() {
                            current_segment.duration = duration;
                            has_segment_data = true;
                        }
                    }
                }
            } else if line.starts_with("#EXT-X-DISCONTINUITY") {
                current_segment.discontinuity = true;
            } else if line.starts_with('#') {
                // 其他标签，跳过
                continue;
            } else {
                // 这是实际的 URL
                if !line.is_empty() {
                    current_segment.url = if line.starts_with("http") {
                        line.to_string()
                    } else {
                        format!("{}{}", self.base_url, line)
                    };
                    
                    if has_segment_data {
                        self.segments.push(current_segment.clone());
                        current_segment = Segment {
                            url: String::new(),
                            duration: 0.0,
                            discontinuity: false,
                        };
                        has_segment_data = false;
                    }
                }
            }
        }

        Ok(())
    }

    fn extract_uri(line: &str) -> Option<String> {
        let re = Regex::new(r#"URI="([^"]*)""#).unwrap();
        re.captures(line)
            .and_then(|caps| caps.get(1))
            .map(|m| m.as_str().to_string())
    }

    fn get_segments(&self) -> &Vec<Segment> {
        &self.segments
    }

    fn get_encryption_info(&self) -> HashMap<&str, &str> {
        let mut info = HashMap::new();
        if let Some(method) = &self.encryption_method {
            info.insert("method", method.as_str());
        }
        if let Some(uri) = &self.key_uri {
            info.insert("uri", uri.as_str());
        }
        if let Some(iv) = &self.key_iv {
            info.insert("iv", iv.as_str());
        }
        info
    }
}

/// M3U8 下载器
#[derive(Clone)]
struct M3U8Downloader {
    client: Client,
    max_workers: usize,
    key_cache: Arc<tokio::sync::Mutex<HashMap<String, Vec<u8>>>>,
}

impl M3U8Downloader {
    fn new(max_workers: usize, timeout: Duration) -> Result<Self> {
        let mut headers = header::HeaderMap::new();
        headers.insert(header::USER_AGENT, header::HeaderValue::from_static(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36"
        ));
        headers.insert(header::ACCEPT, header::HeaderValue::from_static(
            "*/*"
        ));

        let client = Client::builder()
            .default_headers(headers)
            .timeout(timeout)
            .pool_max_idle_per_host(max_workers)
            .build()?;

        Ok(Self {
            client,
            max_workers,
            key_cache: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        })
    }

    fn set_headers(&self, headers: HashMap<String, String>) -> Result<Self> {
        let mut client_builder = Client::builder()
            .timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(self.max_workers);

        let mut header_map = header::HeaderMap::new();
        for (key, value) in headers {
            header_map.insert(
                header::HeaderName::from_bytes(key.as_bytes())?,
                header::HeaderValue::from_str(&value)?
            );
        }
        
        client_builder = client_builder.default_headers(header_map);
        
        Ok(Self {
            client: client_builder.build()?,
            max_workers: self.max_workers,
            key_cache: Arc::clone(&self.key_cache),
        })
    }

    async fn fetch_text(&self, url: &str) -> Result<String> {
        let response = self.client.get(url).send().await?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()).into());
        }
        Ok(response.text().await?)
    }

    async fn fetch_binary(&self, url: &str) -> Result<Vec<u8>> {
        let response = self.client.get(url).send().await?;
        if !response.status().is_success() {
            return Err(format!("HTTP {}", response.status()).into());
        }
        Ok(response.bytes().await?.to_vec())
    }

    async fn download_key(&self, key_uri: &str) -> Result<Vec<u8>> {
        {
            let cache = self.key_cache.lock().await;
            if let Some(key) = cache.get(key_uri) {
                return Ok(key.clone());
            }
        }

        let key_data = self.fetch_binary(key_uri).await?;
        if key_data.len() != 16 {
            return Err(format!("密钥长度错误: {} != 16", key_data.len()).into());
        }

        {
            let mut cache = self.key_cache.lock().await;
            cache.insert(key_uri.to_string(), key_data.clone());
        }

        Ok(key_data)
    }

    fn decrypt_ts(&self, data: &[u8], key: &[u8], iv: Option<&[u8]>) -> Result<Vec<u8>> {
        let iv = match iv {
            Some(v) => {
                if v.starts_with(b"0x") {
                    hex::decode(&v[2..])?
                } else {
                    v.to_vec()
                }
            }
            None => vec![0u8; 15], // 默认 IV
        };

        let cipher = Cbc::<Aes128, Pkcs7>::new_from_slices(key, &iv)?;
        let decrypted = cipher.decrypt_vec(data)?;
        Ok(decrypted)
    }

    async fn download_segment(
        &self,
        segment: &Segment,
        output_dir: &Path,
        decrypt_info: &HashMap<&str, &str>,
        index: usize,
        progress: Arc<tokio::sync::Mutex<usize>>,
    ) -> Result<bool> {
        let filename = output_dir.join(format!("segment_{:06d}.ts", index));
        
        // 下载数据
        let data = self.fetch_binary(&segment.url).await?;
        
        // 解密处理
        let mut final_data = data;
        if let Some(method) = decrypt_info.get("method") {
            if *method == "AES-128" {
                if let Some(key_uri) = decrypt_info.get("uri") {
                    let key = self.download_key(key_uri).await?;
                    
                    // 处理 IV
                    let iv_data = if let Some(iv) = decrypt_info.get("iv") {
                        Some(iv.as_bytes())
                    } else {
                        // 使用切片序号作为 IV
                        let mut default_iv = vec![0u8; 15];
                        default_iv.push(((index + 1) % 256) as u8);
                        Some(default_iv)
                    };
                    
                    final_data = self.decrypt_ts(&final_data, &key, iv_data.as_deref())?;
                }
            }
        }
        
        // 保存文件
        let mut file = File::create(&filename)?;
        file.write_all(&final_data)?;
        
        // 更新进度
        {
            let mut count = progress.lock().await;
            *count += 1;
            println!("[{}/?] 下载完成: {}", count, filename.display());
        }
        
        Ok(true)
    }

    async fn download_init_segment(&self, init_url: &str, output_dir: &Path) -> Result<PathBuf> {
        let filename = output_dir.join("init_segment.ts");
        let data = self.fetch_binary(init_url).await?;
        let mut file = File::create(&filename)?;
        file.write_all(&data)?;
        Ok(filename)
    }

    async fn download_all(
        &self,
        segments: &[Segment],
        output_dir: &Path,
        decrypt_info: &HashMap<&str, &str>,
        init_segment: Option<&str>,
    ) -> Result<bool> {
        // 创建输出目录
        fs::create_dir_all(output_dir)?;
        
        // 下载初始化段
        if let Some(init_url) = init_segment {
            self.download_init_segment(init_url, output_dir).await?;
        }
        
        let total = segments.len();
        let downloaded = Arc::new(tokio::sync::Mutex::new(0));
        let semaphore = Arc::new(Semaphore::new(self.max_workers));
        let mut tasks = JoinSet::new();
        
        for (i, segment) in segments.iter().enumerate() {
            let self_clone = self.clone();
            let segment_clone = segment.clone();
            let output_dir_clone = output_dir.to_path_buf();
            let decrypt_info_clone = decrypt_info.clone();
            let semaphore_clone = Arc::clone(&semaphore);
            let downloaded_clone = Arc::clone(&downloaded);
            
            tasks.spawn(async move {
                let _permit = semaphore_clone.acquire().await?;
                self_clone.download_segment(
                    &segment_clone,
                    &output_dir_clone,
                    &decrypt_info_clone,
                    i,
                    downloaded_clone,
                ).await
            });
        }
        
        let mut success_count = 0;
        while let Some(result) = tasks.join_next().await {
            match result {
                Ok(Ok(true)) => success_count += 1,
                Ok(Ok(false)) => {},
                Ok(Err(e)) => eprintln!("下载任务失败: {}", e),
                Err(e) => eprintln!("任务加入失败: {}", e),
            }
        }
        
        println!("下载完成: {}/{} 个切片", success_count, total);
        Ok(success_count == total)
    }
}

/// TS 切片合并器
struct TSCombiner;

impl TSCombiner {
    fn combine_ts(output_file: &Path, segment_dir: &Path, add_init: bool) -> Result<()> {
        let mut entries: Vec<_> = fs::read_dir(segment_dir)?
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_file())
            .collect();
        
        entries.sort_by_key(|e| e.path().display().to_string());
        
        let mut output = File::create(output_file)?;
        
        // 添加初始化段
        if add_init {
            let init_file = segment_dir.join("init_segment.ts");
            if init_file.exists() {
                let mut init_data = Vec::new();
                File::open(&init_file)?.read_to_end(&mut init_data)?;
                output.write_all(&init_data)?;
            }
        }
        
        // 合并所有切片
        for entry in entries {
            let path = entry.path();
            if let Some(filename) = path.file_name() {
                let filename_str = filename.to_string_lossy();
                if filename_str.starts_with("segment_") && filename_str.ends_with(".ts") {
                    let mut data = Vec::new();
                    File::open(&path)?.read_to_end(&mut data)?;
                    output.write_all(&data)?;
                }
            }
        }
        
        println!("合并完成: {}", output_file.display());
        Ok(())
    }
    
    fn get_file_size(file_path: &Path) -> Result<String> {
        let size = file_path.metadata()?.len();
        let units = ["B", "KB", "MB", "GB"];
        let mut size = size as f64;
        let mut unit_index = 0;
        
        while size >= 1024.0 && unit_index < units.len() - 1 {
            size /= 1024.0;
            unit_index += 1;
        }
        
        Ok(format!("{:.2} {}", size, units[unit_index]))
    }
}

/// FFmpeg 集成
struct FFmpegIntegrator;

impl FFmpegIntegrator {
    fn is_available() -> bool {
        std::process::Command::new("ffmpeg")
            .arg("-version")
            .output()
            .is_ok()
    }
    
    fn transcode(
        input_file: &Path,
        output_file: &Path,
        audio_only: bool,
        quality: &str,
    ) -> Result<()> {
        if !Self::is_available() {
            return Err("FFmpeg 未安装".into());
        }
        
        let mut cmd = std::process::Command::new("ffmpeg");
        cmd.arg("-i").arg(input_file)
           .arg("-y");
        
        if audio_only {
            cmd.arg("-vn")
               .arg("-acodec").arg("aac")
               .arg("-b:a").arg("192k");
        } else {
            match quality {
                "high" => {
                    cmd.arg("-c:v").arg("libx264")
                       .arg("-preset").arg("slow")
                       .arg("-crf").arg("18");
                }
                "low" => {
                    cmd.arg("-c:v").arg("libx264")
                       .arg("-preset").arg("fast")
                       .arg("-crf").arg("28");
                }
                _ => {
                    cmd.arg("-c:v").arg("libx264")
                       .arg("-preset").arg("medium")
                       .arg("-crf").arg("23");
                }
            }
            cmd.arg("-c:a").arg("aac")
               .arg("-b:a").arg("192k");
        }
        
        cmd.arg(output_file);
        
        println!("开始转码: {:?}", cmd);
        
        let output = cmd.output()?;
        if output.status.success() {
            println!("转码完成: {}", output_file.display());
            Ok(())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(format!("转码失败: {}", stderr).into())
        }
    }
}

/// M3U8 下载管理器
struct M3U8DownloadManager {
    downloader: M3U8Downloader,
}

impl M3U8DownloadManager {
    fn new(max_workers: usize, timeout: Duration) -> Result<Self> {
        let downloader = M3U8Downloader::new(max_workers, timeout)?;
        Ok(Self { downloader })
    }
    
    fn set_headers(&mut self, headers: HashMap<String, String>) -> Result<()> {
        self.downloader = self.downloader.set_headers(headers)?;
        Ok(())
    }
    
    async fn download_from_url(
        &self,
        m3u8_url: &str,
        output_dir: Option<&str>,
        output_name: Option<&str>,
        use_ffmpeg: bool,
        audio_only: bool,
        quality: &str,
    ) -> Result<()> {
        // 解析 URL
        let output_dir = output_dir.unwrap_or_else(|| {
            let dt = Local::now();
            format!("output_{}", dt.format("%Y%m%d_%H%M%S"))
        });
        
        let output_name = output_name
            .or_else(|| {
                Path::new(m3u8_url)
                    .file_stem()
                    .and_then(|s| s.to_str())
            })
            .unwrap_or("output");
        
        let output_path = Path::new(&output_dir);
        fs::create_dir_all(output_path)?;
        
        println!("开始下载: {}", m3u8_url);
        println!("输出目录: {}", output_dir);
        
        // 下载 M3U8 内容
        let m3u8_content = self.downloader.fetch_text(m3u8_url).await?;
        
        // 解析 M3U8
        let base_url = m3u8_url.rsplit_once('/')
            .map(|(base, _)| format!("{}/", base))
            .unwrap_or_else(|| m3u8_url.to_string());
        
        let mut parser = M3U8Parser::new(base_url);
        parser.parse(&m3u8_content)?;
        
        let segments = parser.get_segments();
        let encryption_info = parser.get_encryption_info();
        let init_segment = parser.init_segment.as_deref();
        
        if segments.is_empty() {
            return Err("没有找到切片".into());
        }
        
        println!("找到 {} 个切片", segments.len());
        if let Some(method) = encryption_info.get("method") {
            println!("加密方式: {}", method);
        }
        
        // 下载所有切片
        let success = self.downloader.download_all(
            segments,
            output_path,
            &encryption_info,
            init_segment,
        ).await?;
        
        if !success {
            return Err("部分切片下载失败".into());
        }
        
        // 合并文件
        let final_file = output_path.join(format!("{}.ts", output_name));
        let has_init = init_segment.is_some();
        TSCombiner::combine_ts(&final_file, output_path, has_init)?;
        
        // 转码处理
        if use_ffmpeg {
            if !FFmpegIntegrator::is_available() {
                println!("警告: FFmpeg 不可用，跳过转码");
            } else {
                let transcode_file = output_path.join(format!("{}.mp4", output_name));
                FFmpegIntegrator::transcode(&final_file, &transcode_file, audio_only, quality)?;
                // 转码成功，删除原始文件
                fs::remove_file(&final_file)?;
                println!("最终文件: {}", transcode_file.display());
                let size = TSCombiner::get_file_size(&transcode_file)?;
                println!("文件大小: {}", size);
                return Ok(());
            }
        }
        
        println!("最终文件: {}", final_file.display());
        let size = TSCombiner::get_file_size(&final_file)?;
        println!("文件大小: {}", size);
        
        Ok(())
    }
}

/// 解析请求头字符串
fn parse_headers(header_strings: &[String]) -> HashMap<String, String> {
    let mut headers = HashMap::new();
    for header in header_strings {
        if let Some((key, value)) = header.split_once(':') {
            headers.insert(key.trim().to_string(), value.trim().to_string());
        }
    }
    headers
}

/// 主函数
#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    
    if args.len() < 2 {
        println!("M3U8 多线程下载器 - Rust 版本");
        println!("基于 cat-catch 扩展的下载逻辑");
        println!();
        println!("用法: {} <M3U8 URL> [选项]", args[0]);
        println!();
        println!("选项:");
        println!("  -o, --output <目录>     输出目录");
        println!("  -n, --name <文件名>     输出文件名");
        println!("  -t, --threads <数量>    下载线程数 (默认: 6)");
        println!("  --timeout <秒>          超时时间 (默认: 30)");
        println!("  -H, --header <头>       自定义请求头 (格式: Key: Value)");
        println!("  --ffmpeg                使用 FFmpeg 转码");
        println!("  --audio-only            只保留音频");
        println!("  --quality <级别>        转码质量 (low/medium/high)");
        println!("  -v, --verbose           详细日志");
        println!();
        println!("示例:");
        println!("  {} \"https://example.com/video.m3u8\"", args[0]);
        println!("  {} \"https://example.com/video.m3u8\" -t 10 --ffmpeg", args[0]);
        println!("  {} \"https://example.com/audio.m3u8\" --audio-only --ffmpeg", args[0]);
        return Ok(());
    }
    
    let url = &args[1];
    let mut output_dir = None;
    let mut output_name = None;
    let mut threads = 6;
    let mut timeout = 30;
    let mut header_strings = Vec::new();
    let mut use_ffmpeg = false;
    let mut audio_only = false;
    let mut quality = "medium";
    let mut verbose = false;
    
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--output" => {
                if i + 1 < args.len() {
                    output_dir = Some(&args[i + 1]);
                    i += 2;
                } else {
                    eprintln!("错误: {} 需要参数", args[i]);
                    return Ok(());
                }
            }
            "-n" | "--name" => {
                if i + 1 < args.len() {
                    output_name = Some(&args[i + 1]);
                    i += 2;
                } else {
                    eprintln!("错误: {} 需要参数", args[i]);
                    return Ok(());
                }
            }
            "-t" | "--threads" => {
                if i + 1 < args.len() {
                    threads = args[i + 1].parse().unwrap_or(6);
                    i += 2;
                } else {
                    eprintln!("错误: {} 需要参数", args[i]);
                    return Ok(());
                }
            }
            "--timeout" => {
                if i + 1 < args.len() {
                    timeout = args[i + 1].parse().unwrap_or(30);
                    i += 2;
                } else {
                    eprintln!("错误: {} 需要参数", args[i]);
                    return Ok(());
                }
            }
            "-H" | "--header" => {
                if i + 1 < args.len() {
                    header_strings.push(args[i + 1].clone());
                    i += 2;
                } else {
                    eprintln!("错误: {} 需要参数", args[i]);
                    return Ok(());
                }
            }
            "--ffmpeg" => {
                use_ffmpeg = true;
                i += 1;
            }
            "--audio-only" => {
                audio_only = true;
                i += 1;
            }
            "--quality" => {
                if i + 1 < args.len() {
                    quality = &args[i + 1];
                    i += 2;
                } else {
                    eprintln!("错误: {} 需要参数", args[i]);
                    return Ok(());
                }
            }
            "-v" | "--verbose" => {
                verbose = true;
                i += 1;
            }
            _ => {
                eprintln!("未知选项: {}", args[i]);
                return Ok(());
            }
        }
    }
    
    if verbose {
        // 设置详细日志
        std::env::set_var("RUST_LOG", "debug");
    }
    
    // 解析请求头
    let headers = parse_headers(&header_strings);
    
    // 创建管理器
    let mut manager = M3U8DownloadManager::new(threads, Duration::from_secs(timeout))?;
    manager.set_headers(headers)?;
    
    // 执行下载
    match manager.download_from_url(
        url,
        output_dir,
        output_name,
        use_ffmpeg,
        audio_only,
        quality,
    ).await {
        Ok(()) => {
            println!("\n✅ 下载成功！");
            Ok(())
        }
        Err(e) => {
            eprintln!("\n❌ 下载失败: {}", e);
            Err(e)
        }
    }
}