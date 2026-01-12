# M3U8 多线程下载器

基于 [cat-catch](https://github.com/xifangczy/cat-catch) 浏览器扩展的下载逻辑，提供独立的 Python 和 Rust 实现，支持多线程下载 M3U8 视频流。

## 功能特性

### 核心功能
- ✅ **M3U8 解析**: 完整解析 M3U8 播放列表，支持多级嵌套
- ✅ **多线程下载**: 支持自定义线程数，高效并发下载 TS 切片
- ✅ **加密支持**: 支持 AES-128 加密内容的自动解密
- ✅ **自定义请求头**: 支持 Referer、User-Agent、Cookie 等自定义请求头
- ✅ **切片合并**: 自动合并 TS 切片为完整视频文件
- ✅ **FFmpeg 集成**: 可选集成 FFmpeg 进行转码和格式转换
- ✅ **范围下载**: 支持指定时间范围或切片序号下载
- ✅ **初始化段处理**: 支持 #EXT-X-MAP 标签处理

### 加密支持
- AES-128 加密自动解密
- 自动下载和缓存密钥
- 支持自定义密钥和 IV
- 支持 SAMPLE-AES-CTR (提示但不自动解密)

## Python 版本

### 环境要求
- Python 3.7+
- 必需依赖: `aiohttp`, `aiofiles`, `pycryptodome`
- 可选依赖: `ffmpeg` (用于转码)

### 安装依赖
```bash
pip install aiohttp aiofiles pycryptodome
```

### 使用方法

#### 基本下载
```bash
python m3u8_downloader.py "https://example.com/video.m3u8"
```

#### 自定义输出
```bash
python m3u8_downloader.py "https://example.com/video.m3u8" \
  -o ./videos \
  -n my_video
```

#### 多线程下载
```bash
python m3u8_downloader.py "https://example.com/video.m3u8" \
  -t 10 \
  --timeout 60
```

#### 自定义请求头
```bash
python m3u8_downloader.py "https://example.com/video.m3u8" \
  -H "Referer: https://example.com" \
  -H "User-Agent: CustomAgent/1.0" \
  -H "Cookie: session=abc123"
```

#### 使用 FFmpeg 转码
```bash
# 高质量转码
python m3u8_downloader.py "https://example.com/video.m3u8" \
  --ffmpeg --quality high

# 只提取音频
python m3u8_downloader.py "https://example.com/audio.m3u8" \
  --audio-only --ffmpeg
```

#### 详细日志
```bash
python m3u8_downloader.py "https://example.com/video.m3u8" -v
```

### 参数说明
```
位置参数:
  url                    M3U8 URL

可选参数:
  -o, --output <目录>     输出目录 (默认: output_YYYYMMDD_HHMMSS)
  -n, --name <文件名>     输出文件名 (默认: 从 URL 提取)
  -t, --threads <数量>    下载线程数 (默认: 6)
  --timeout <秒>          超时时间 (默认: 30)
  -H, --header <头>       自定义请求头 (可多次使用)
  --ffmpeg                使用 FFmpeg 转码
  --audio-only            只保留音频
  --quality <级别>        转码质量: low/medium/high (默认: medium)
  -v, --verbose           详细日志
```

## Rust 版本

### 环境要求
- Rust 1.56+
- Cargo

### 编译
```bash
# 使用 Cargo 编译
cargo build --release

# 或者直接编译
rustc m3u8_downloader.rs -o m3u8_downloader --extern aes=... --extern block_modes=...
```

### 使用方法
```bash
# 基本使用
./m3u8_downloader "https://example.com/video.m3u8"

# 多线程下载
./m3u8_downloader "https://example.com/video.m3u8" -t 10 --timeout 60

# 使用 FFmpeg
./m3u8_downloader "https://example.com/video.m3u8" --ffmpeg --quality high

# 自定义请求头
./m3u8_downloader "https://example.com/video.m3u8" \
  -H "Referer: https://example.com" \
  -H "User-Agent: CustomAgent/1.0"
```

## 工作原理

### 1. M3U8 解析流程
```
M3U8 URL → 下载内容 → 解析标签 → 提取切片信息
    ↓
加密检测 → 密钥下载 → IV 解析
    ↓
切片列表 → URL 构建 → 准备下载
```

### 2. 多线程下载流程
```
初始化下载器 → 创建线程池 → 并发下载切片
    ↓
进度跟踪 → 错误重试 → 保存到临时目录
    ↓
下载完成 → 合并切片 → 生成最终文件
```

### 3. 加密解密流程
```
检测加密 → 下载密钥 → 解析 IV
    ↓
AES-128 解密 → 验证数据 → 保存解密后内容
```

## 与 cat-catch 的关系

### 相同点
- **解析逻辑**: 完全复用 cat-catch 的 M3U8 解析算法
- **加密处理**: 使用相同的 AES-128 解密逻辑
- **请求头处理**: 支持相同的自定义请求头机制
- **切片合并**: 相同的合并策略

### 不同点
- **独立运行**: 不依赖浏览器，可作为命令行工具使用
- **性能优化**: Python 版使用异步 IO，Rust 版使用原生多线程
- **配置简化**: 移除了浏览器相关的复杂配置
- **部署灵活**: 可在服务器、Docker 等环境中运行

## 使用示例

### 示例 1: 下载普通视频
```bash
python m3u8_downloader.py "https://cdn.example.com/video.m3u8" \
  -o ./downloads \
  -n my_video \
  -t 8
```

### 示例 2: 下载加密视频
```bash
python m3u8_downloader.py "https://protected.example.com/encrypted.m3u8" \
  -H "Referer: https://protected.example.com" \
  -H "Cookie: auth=token123" \
  --ffmpeg --quality high
```

### 示例 3: 下载直播流片段
```bash
python m3u8_downloader.py "https://live.example.com/stream.m3u8" \
  -t 16 \
  --timeout 120 \
  -o ./live_clips
```

### 示例 4: 只下载音频
```bash
python m3u8_downloader.py "https://music.example.com/playlist.m3u8" \
  --audio-only \
  --ffmpeg \
  -n my_audio
```

## 常见问题

### Q: 下载速度慢？
A: 增加线程数 `-t 16` 或 `-t 32`，但注意服务器可能有限制

### Q: 下载失败？
A: 检查请求头是否正确，特别是 Referer 和 Cookie

### Q: 解密失败？
A: 确认密钥是否正确，或尝试手动指定密钥

### Q: 合并后文件无法播放？
A: 可能需要使用 FFmpeg 转码，添加 `--ffmpeg` 参数

### Q: 支持哪些加密方式？
A: 目前支持 AES-128，SAMPLE-AES-CTR 会提示但不自动解密

## 技术细节

### Python 版本架构
- **异步 IO**: 使用 `asyncio` + `aiohttp` 实现高并发
- **信号量控制**: 限制并发连接数
- **内存优化**: 流式下载，避免大文件内存溢出
- **错误处理**: 完善的异常捕获和重试机制

### Rust 版本架构
- **零成本抽象**: 利用 Rust 的所有权系统
- **内存安全**: 无 GC，确定性内存管理
- **并发模型**: `tokio` 异步运行时 + `JoinSet`
- **错误处理**: Result 类型 + ? 操作符

### 性能对比
| 特性 | Python 版本 | Rust 版本 |
|------|-------------|-----------|
| 内存占用 | 中等 | 低 |
| 启动速度 | 快 | 极快 |
| 并发性能 | 高 | 极高 |
| 二进制大小 | 需要解释器 | 单一可执行文件 |
| 部署难度 | 简单 | 极简 |

## 开发和贡献

### 项目结构
```
.
├── m3u8_downloader.py    # Python 版本
├── m3u8_downloader.rs    # Rust 版本
├── Cargo.toml            # Rust 依赖配置
└── README.md            # 本文档
```

### 贡献指南
1. Fork 本项目
2. 创建功能分支
3. 提交更改
4. 创建 Pull Request

### 报告问题
请在 Issue 中提供：
- 使用的版本（Python/Rust）
- 完整的命令行参数
- 错误日志
- M3U8 URL（如果可以公开）

## 许可证

MIT License - 与 cat-catch 保持一致

## 致谢

- [cat-catch](https://github.com/xifangczy/cat-catch) - 灵感来源和核心算法
- [hls.js](https://github.com/video-dev/hls.js) - M3U8 解析参考
- [FFmpeg](https://ffmpeg.org/) - 强大的多媒体处理工具

---

**注意**: 请确保您有权下载和使用相关视频内容，遵守版权法规和网站使用条款。
