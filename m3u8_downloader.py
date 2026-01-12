#!/usr/bin/env python3
"""
M3U8 多线程下载器
基于 cat-catch 扩展的下载逻辑，使用 Python 实现独立的 M3U8 下载和处理工具

功能：
- 解析 M3U8 播放列表
- 多线程下载 TS 切片
- 支持加密内容解密
- 支持自定义请求头
- 合并 TS 切片为最终视频文件
- 可选集成 FFmpeg 进行转码
"""

import argparse
import asyncio
import aiohttp
import aiofiles
import os
import sys
import re
import json
import base64
import hashlib
from urllib.parse import urljoin, urlparse
from typing import List, Dict, Optional, Tuple
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
import logging
from datetime import datetime

# 需要安装的依赖：pip install aiohttp aiofiles pycryptodome
try:
    from Crypto.Cipher import AES
    from Crypto.Util.Padding import unpad
except ImportError:
    print("错误: 需要安装 pycryptodome")
    print("请运行: pip install pycryptodome")
    sys.exit(1)

# 配置日志
logging.basicConfig(
    level=logging.INFO,
    format='%(asctime)s - %(levelname)s - %(message)s'
)
logger = logging.getLogger(__name__)


class M3U8Parser:
    """M3U8 解析器"""
    
    def __init__(self, base_url: str = None):
        self.base_url = base_url
        self.segments = []
        self.keys = {}
        self.init_segment = None
        self.version = None
        self.target_duration = None
        self.media_sequence = 0
        self.is_live = False
        self.encryption_method = None
        self.key_uri = None
        self.key_iv = None
        
    def parse(self, content: str) -> bool:
        """解析 M3U8 内容"""
        lines = content.strip().split('\n')
        if not lines or lines[0] != '#EXTM3U':
            logger.error("无效的 M3U8 文件")
            return False
            
        current_segment = {}
        
        for line in lines:
            line = line.strip()
            if not line:
                continue
                
            if line.startswith('#EXT-X-VERSION:'):
                self.version = int(line.split(':')[1])
                
            elif line.startswith('#EXT-X-TARGETDURATION:'):
                self.target_duration = float(line.split(':')[1])
                
            elif line.startswith('#EXT-X-MEDIA-SEQUENCE:'):
                self.media_sequence = int(line.split(':')[1])
                
            elif line.startswith('#EXT-X-PLAYLIST-TYPE:'):
                playlist_type = line.split(':')[1]
                self.is_live = (playlist_type == 'EVENT')
                
            elif line.startswith('#EXT-X-KEY:'):
                # 解析加密信息
                params = {}
                for match in re.finditer(r'([A-Z]+)="([^"]*)"', line):
                    params[match.group(1)] = match.group(2)
                
                method = params.get('METHOD', 'NONE')
                if method != 'NONE':
                    self.encryption_method = method
                    self.key_uri = params.get('URI')
                    if 'IV' in params:
                        self.key_iv = params['IV']
                        
            elif line.startswith('#EXT-X-MAP:'):
                # 初始化段
                uri_match = re.search(r'URI="([^"]*)"', line)
                if uri_match:
                    self.init_segment = uri_match.group(1)
                    
            elif line.startswith('#EXTINF:'):
                # 时长信息
                duration = float(line.split(':')[1].split(',')[0])
                current_segment['duration'] = duration
                
            elif line.startswith('#EXT-X-DISCONTINUITY'):
                current_segment['discontinuity'] = True
                
            elif line.startswith('#'):
                # 其他标签，跳过
                continue
                
            else:
                # 这是实际的 URL
                if line:
                    current_segment['url'] = line
                    # 处理相对 URL
                    if self.base_url and not line.startswith('http'):
                        current_segment['url'] = urljoin(self.base_url, line)
                    
                    # 添加到切片列表
                    self.segments.append(current_segment.copy())
                    current_segment = {}
                    
        return True
    
    def get_segments(self) -> List[Dict]:
        """获取所有切片"""
        return self.segments
    
    def get_encryption_info(self) -> Dict:
        """获取加密信息"""
        return {
            'method': self.encryption_method,
            'uri': self.key_uri,
            'iv': self.key_iv
        }


class M3U8Downloader:
    """M3U8 下载器"""
    
    def __init__(self, max_workers: int = 6, timeout: int = 30):
        self.max_workers = max_workers
        self.timeout = timeout
        self.session = None
        self.headers = {}
        self.key_cache = {}
        self.downloaded = 0
        self.total = 0
        
    async def __aenter__(self):
        """异步上下文管理器"""
        connector = aiohttp.TCPConnector(limit=self.max_workers * 2, limit_per_host=self.max_workers)
        timeout_config = aiohttp.ClientTimeout(total=self.timeout)
        self.session = aiohttp.ClientSession(connector=connector, timeout=timeout_config)
        return self
        
    async def __aexit__(self, exc_type, exc_val, exc_tb):
        """退出异步上下文"""
        if self.session:
            await self.session.close()
    
    def set_headers(self, headers: Dict):
        """设置请求头"""
        self.headers = headers
    
    async def fetch_text(self, url: str) -> str:
        """获取文本内容"""
        try:
            async with self.session.get(url, headers=self.headers) as response:
                if response.status == 200:
                    return await response.text()
                else:
                    raise Exception(f"HTTP {response.status}")
        except Exception as e:
            logger.error(f"获取失败 {url}: {e}")
            raise
    
    async def fetch_binary(self, url: str) -> bytes:
        """获取二进制内容"""
        try:
            async with self.session.get(url, headers=self.headers) as response:
                if response.status == 200:
                    return await response.read()
                else:
                    raise Exception(f"HTTP {response.status}")
        except Exception as e:
            logger.error(f"下载失败 {url}: {e}")
            raise
    
    async def download_key(self, key_uri: str) -> bytes:
        """下载加密密钥"""
        if key_uri in self.key_cache:
            return self.key_cache[key_uri]
            
        try:
            key_data = await self.fetch_binary(key_uri)
            if len(key_data) == 16:
                self.key_cache[key_uri] = key_data
                return key_data
            else:
                raise Exception(f"密钥长度错误: {len(key_data)} != 16")
        except Exception as e:
            logger.error(f"下载密钥失败: {e}")
            raise
    
    def decrypt_ts(self, data: bytes, key: bytes, iv: Optional[bytes] = None) -> bytes:
        """解密 TS 切片"""
        if iv is None:
            # 使用默认 IV（切片序号）
            iv = bytes([0] * 15 + [1])
        
        # 移除 IV 前缀
        if iv.startswith(b'0x'):
            iv = bytes.fromhex(iv[2:])
        elif isinstance(iv, str) and iv.startswith('0x'):
            iv = bytes.fromhex(iv[2:])
        
        cipher = AES.new(key, AES.MODE_CBC, iv)
        try:
            decrypted = cipher.decrypt(data)
            # PKCS7 填充
            if decrypted[-1] <= 16:
                decrypted = unpad(decrypted, AES.block_size)
            return decrypted
        except Exception as e:
            logger.warning(f"解密可能失败: {e}")
            return data
    
    async def download_segment(self, segment: Dict, output_dir: Path, 
                             decrypt_info: Dict = None, index: int = 0) -> bool:
        """下载单个切片"""
        url = segment['url']
        filename = output_dir / f"segment_{index:06d}.ts"
        
        try:
            # 下载数据
            data = await self.fetch_binary(url)
            
            # 解密处理
            if decrypt_info and decrypt_info.get('method') == 'AES-128':
                key_uri = decrypt_info.get('uri')
                if key_uri:
                    key = await self.download_key(key_uri)
                    
                    # 处理 IV
                    iv = decrypt_info.get('iv')
                    if iv:
                        # 从 #EXT-X-KEY 解析的 IV
                        if isinstance(iv, str):
                            if iv.startswith('0x'):
                                iv = bytes.fromhex(iv[2:])
                            else:
                                iv = bytes.fromhex(iv)
                    else:
                        # 使用切片序号作为 IV
                        iv = bytes([0] * 15 + [(index + 1) % 256])
                    
                    data = self.decrypt_ts(data, key, iv)
            
            # 保存文件
            async with aiofiles.open(filename, 'wb') as f:
                await f.write(data)
            
            self.downloaded += 1
            logger.info(f"[{self.downloaded}/{self.total}] 下载完成: {filename.name}")
            return True
            
        except Exception as e:
            logger.error(f"下载切片失败 {url}: {e}")
            return False
    
    async def download_init_segment(self, init_url: str, output_dir: Path) -> Optional[Path]:
        """下载初始化段"""
        if not init_url:
            return None
            
        filename = output_dir / "init_segment.ts"
        try:
            data = await self.fetch_binary(init_url)
            async with aiofiles.open(filename, 'wb') as f:
                await f.write(data)
            logger.info(f"初始化段下载完成: {filename}")
            return filename
        except Exception as e:
            logger.error(f"下载初始化段失败: {e}")
            return None
    
    async def download_all(self, segments: List[Dict], output_dir: Path, 
                          decrypt_info: Dict = None, init_segment: str = None) -> bool:
        """下载所有切片"""
        self.total = len(segments)
        self.downloaded = 0
        
        # 创建输出目录
        output_dir.mkdir(parents=True, exist_ok=True)
        
        # 下载初始化段
        if init_segment:
            await self.download_init_segment(init_segment, output_dir)
        
        # 下载切片
        tasks = []
        semaphore = asyncio.Semaphore(self.max_workers)
        
        async def download_with_semaphore(segment, index):
            async with semaphore:
                return await self.download_segment(segment, output_dir, decrypt_info, index)
        
        for i, segment in enumerate(segments):
            task = download_with_semaphore(segment, i)
            tasks.append(task)
        
        results = await asyncio.gather(*tasks, return_exceptions=True)
        
        # 检查结果
        success_count = sum(1 for r in results if r is True)
        logger.info(f"下载完成: {success_count}/{self.total} 个切片")
        
        return success_count == self.total


class TSCombiner:
    """TS 切片合并器"""
    
    @staticmethod
    def combine_ts(output_file: Path, segment_dir: Path, add_init: bool = False):
        """合并 TS 切片"""
        ts_files = sorted(segment_dir.glob("segment_*.ts"))
        
        if not ts_files:
            logger.error("没有找到 TS 切片")
            return False
        
        with open(output_file, 'wb') as outfile:
            # 添加初始化段
            if add_init:
                init_file = segment_dir / "init_segment.ts"
                if init_file.exists():
                    with open(init_file, 'rb') as f:
                        outfile.write(f.read())
            
            # 合并所有切片
            for ts_file in ts_files:
                with open(ts_file, 'rb') as f:
                    outfile.write(f.read())
        
        logger.info(f"合并完成: {output_file}")
        return True
    
    @staticmethod
    def get_file_size(file_path: Path) -> str:
        """获取文件大小"""
        size = file_path.stat().st_size
        for unit in ['B', 'KB', 'MB', 'GB']:
            if size < 1024:
                return f"{size:.2f} {unit}"
            size /= 1024
        return f"{size:.2f} TB"


class FFmpegIntegrator:
    """FFmpeg 集成"""
    
    @staticmethod
    def is_available() -> bool:
        """检查 FFmpeg 是否可用"""
        import subprocess
        try:
            subprocess.run(['ffmpeg', '-version'], 
                         capture_output=True, check=True)
            return True
        except (subprocess.CalledProcessError, FileNotFoundError):
            return False
    
    @staticmethod
    def transcode(input_file: Path, output_file: Path, 
                 audio_only: bool = False, quality: str = "medium") -> bool:
        """转码视频"""
        import subprocess
        
        if not FFmpegIntegrator.is_available():
            logger.error("FFmpeg 未安装")
            return False
        
        cmd = ['ffmpeg', '-i', str(input_file), '-y']
        
        if audio_only:
            cmd.extend(['-vn', '-acodec', 'aac', '-b:a', '192k'])
        else:
            # 视频转码设置
            if quality == "high":
                cmd.extend(['-c:v', 'libx264', '-preset', 'slow', '-crf', '18'])
            elif quality == "low":
                cmd.extend(['-c:v', 'libx264', '-preset', 'fast', '-crf', '28'])
            else:
                cmd.extend(['-c:v', 'libx264', '-preset', 'medium', '-crf', '23'])
            
            cmd.extend(['-c:a', 'aac', '-b:a', '192k'])
        
        cmd.append(str(output_file))
        
        try:
            logger.info(f"开始转码: {' '.join(cmd)}")
            result = subprocess.run(cmd, capture_output=True, text=True)
            if result.returncode == 0:
                logger.info(f"转码完成: {output_file}")
                return True
            else:
                logger.error(f"转码失败: {result.stderr}")
                return False
        except Exception as e:
            logger.error(f"转码异常: {e}")
            return False


class M3U8DownloadManager:
    """M3U8 下载管理器"""
    
    def __init__(self, max_workers: int = 6, timeout: int = 30):
        self.downloader = M3U8Downloader(max_workers, timeout)
        self.parser = M3U8Parser()
        self.combiner = TSCombiner()
        
    def set_headers(self, headers: Dict):
        """设置请求头"""
        self.downloader.set_headers(headers)
    
    async def download_from_url(self, m3u8_url: str, output_dir: str = None,
                              output_name: str = None, use_ffmpeg: bool = False,
                              audio_only: bool = False, quality: str = "medium") -> bool:
        """从 M3U8 URL 下载"""
        
        # 解析 URL
        if not output_dir:
            output_dir = f"output_{datetime.now().strftime('%Y%m%d_%H%M%S')}"
        
        if not output_name:
            # 从 URL 提取文件名
            parsed = urlparse(m3u8_url)
            output_name = Path(parsed.path).stem or "output"
        
        output_path = Path(output_dir)
        output_path.mkdir(parents=True, exist_ok=True)
        
        logger.info(f"开始下载: {m3u8_url}")
        logger.info(f"输出目录: {output_path}")
        
        try:
            # 下载 M3U8 内容
            m3u8_content = await self.downloader.fetch_text(m3u8_url)
            
            # 解析 M3U8
            self.parser.base_url = m3u8_url.rsplit('/', 1)[0] + '/'
            if not self.parser.parse(m3u8_content):
                return False
            
            segments = self.parser.get_segments()
            encryption_info = self.parser.get_encryption_info()
            init_segment = self.parser.init_segment
            
            if not segments:
                logger.error("没有找到切片")
                return False
            
            logger.info(f"找到 {len(segments)} 个切片")
            if encryption_info.get('method'):
                logger.info(f"加密方式: {encryption_info['method']}")
            
            # 下载所有切片
            async with self.downloader:
                success = await self.downloader.download_all(
                    segments, output_path, encryption_info, init_segment
                )
            
            if not success:
                logger.error("部分切片下载失败")
                return False
            
            # 合并文件
            final_file = output_path / f"{output_name}.ts"
            has_init = bool(init_segment)
            self.combiner.combine_ts(final_file, output_path, has_init)
            
            # 转码处理
            if use_ffmpeg:
                if not FFmpegIntegrator.is_available():
                    logger.warning("FFmpeg 不可用，跳过转码")
                else:
                    transcode_file = output_path / f"{output_name}.mp4"
                    if FFmpegIntegrator.transcode(final_file, transcode_file, audio_only, quality):
                        # 转码成功，删除原始文件
                        final_file.unlink()
                        final_file = transcode_file
            
            # 显示结果
            size = self.combiner.get_file_size(final_file)
            logger.info(f"最终文件: {final_file} ({size})")
            
            return True
            
        except Exception as e:
            logger.error(f"下载失败: {e}")
            return False


def parse_headers(header_strings: List[str]) -> Dict:
    """解析请求头字符串"""
    headers = {}
    for header in header_strings:
        if ':' in header:
            key, value = header.split(':', 1)
            headers[key.strip()] = value.strip()
    return headers


def main():
    """主函数"""
    parser = argparse.ArgumentParser(
        description="M3U8 多线程下载器 - 基于 cat-catch 逻辑",
        formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog="""
示例:
  # 基本下载
  python m3u8_downloader.py "https://example.com/video.m3u8"
  
  # 自定义线程数和请求头
  python m3u8_downloader.py "https://example.com/video.m3u8" -t 10 -H "Referer: https://example.com" -H "User-Agent: Custom"
  
  # 使用 FFmpeg 转码
  python m3u8_downloader.py "https://example.com/video.m3u8" --ffmpeg --quality high
  
  # 只下载音频
  python m3u8_downloader.py "https://example.com/audio.m3u8" --audio-only --ffmpeg
        """
    )
    
    parser.add_argument("url", help="M3U8 URL")
    parser.add_argument("-o", "--output", help="输出目录")
    parser.add_argument("-n", "--name", help="输出文件名")
    parser.add_argument("-t", "--threads", type=int, default=6, help="下载线程数 (默认: 6)")
    parser.add_argument("--timeout", type=int, default=30, help="超时时间 (秒，默认: 30)")
    parser.add_argument("-H", "--header", action="append", help="自定义请求头 (格式: Key: Value)")
    parser.add_argument("--ffmpeg", action="store_true", help="使用 FFmpeg 转码")
    parser.add_argument("--audio-only", action="store_true", help="只保留音频")
    parser.add_argument("--quality", choices=["low", "medium", "high"], default="medium", help="转码质量")
    parser.add_argument("-v", "--verbose", action="store_true", help="详细日志")
    
    args = parser.parse_args()
    
    if args.verbose:
        logging.getLogger().setLevel(logging.DEBUG)
    
    # 解析请求头
    headers = parse_headers(args.header or [])
    
    # 创建管理器
    manager = M3U8DownloadManager(max_workers=args.threads, timeout=args.timeout)
    manager.set_headers(headers)
    
    # 执行下载
    import asyncio
    result = asyncio.run(
        manager.download_from_url(
            args.url,
            args.output,
            args.name,
            args.ffmpeg,
            args.audio_only,
            args.quality
        )
    )
    
    if result:
        print("\n✅ 下载成功！")
        sys.exit(0)
    else:
        print("\n❌ 下载失败！")
        sys.exit(1)


if __name__ == "__main__":
    main()