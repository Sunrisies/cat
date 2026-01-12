# 快速开始指南

## Python 版本（推荐新手）

### 1. 安装 Python
确保已安装 Python 3.7 或更高版本：
```bash
python --version
```

### 2. 安装依赖
```bash
pip install aiohttp aiofiles pycryptodome
```

### 3. 下载并运行
```bash
# 下载脚本
wget https://raw.githubusercontent.com/your-repo/m3u8-downloader/main/m3u8_downloader.py

# 运行示例
python m3u8_downloader.py "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8"
```

### 4. 验证安装
如果看到类似输出，说明安装成功：
```
2024-01-12 08:00:00 - INFO - 开始下载: https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8
2024-01-12 08:00:01 - INFO - 找到 10 个切片
2024-01-12 08:00:02 - INFO - [1/10] 下载完成: segment_000001.ts
...
```

## Rust 版本（高性能）

### 1. 安装 Rust
```bash
# 使用官方安装器
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh

# 或使用包管理器
# macOS: brew install rust
# Ubuntu: apt install rustc cargo
```

### 2. 编译项目
```bash
# 下载源码
git clone https://github.com/your-repo/m3u8-downloader.git
cd m3u8-downloader

# 编译
cargo build --release

# 或者直接编译单个文件
rustc m3u8_downloader.rs -o m3u8_downloader \
  --extern tokio=$(cargo metadata --format-version 1 | jq -r '.packages[] | select(.name == "tokio") | .manifest_path' | sed 's/Cargo.toml//') \
  --extern reqwest=...
```

### 3. 运行
```bash
./target/release/m3u8_downloader "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8"
```

## 测试用例

### 测试 1: 公开测试流
```bash
# Python
python m3u8_downloader.py "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8" -o ./test1

# Rust
./m3u8_downloader "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8" -o ./test1
```

### 测试 2: 多线程下载
```bash
# 使用 16 个线程
python m3u8_downloader.py "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8" -t 16 -o ./test2
```

### 测试 3: FFmpeg 转码
```bash
# 需要先安装 FFmpeg
# Ubuntu: apt install ffmpeg
# macOS: brew install ffmpeg

python m3u8_downloader.py "https://test-streams.mux.dev/x36xhzz/x36xhzz.m3u8" --ffmpeg --quality high -o ./test3
```

### 测试 4: 自定义请求头
```bash
python m3u8_downloader.py "https://example.com/protected.m3u8" \
  -H "Referer: https://example.com" \
  -H "User-Agent: Mozilla/5.0" \
  -H "Cookie: session=abc123" \
  -o ./test4
```

## 常见问题解决

### 问题 1: "ModuleNotFoundError: No module named 'aiohttp'"
**解决**: 重新安装依赖
```bash
pip install --upgrade aiohttp aiofiles pycryptodome
```

### 问题 2: "Connection timeout"
**解决**: 增加超时时间
```bash
python m3u8_downloader.py "url" --timeout 60
```

### 问题 3: "HTTP 403 Forbidden"
**解决**: 添加正确的请求头
```bash
python m3u8_downloader.py "url" -H "Referer: https://example.com" -H "User-Agent: Custom"
```

### 问题 4: "FFmpeg not found"
**解决**: 安装 FFmpeg 或移除 --ffmpeg 参数
```bash
# Ubuntu/Debian
sudo apt update && sudo apt install ffmpeg

# macOS
brew install ffmpeg

# Windows
# 下载 FFmpeg 并添加到 PATH
```

## 性能优化建议

### Python 版本
```bash
# 1. 增加线程数（根据网络和服务器限制）
python m3u8_downloader.py "url" -t 32

# 2. 使用更快的网络
# 3. 在 SSD 上运行以提高 I/O 性能
# 4. 关闭其他占用带宽的应用
```

### Rust 版本
```bash
# 1. 使用 release 构建
cargo build --release

# 2. 调整系统限制（Linux）
ulimit -n 65536  # 增加文件描述符限制

# 3. 使用更快的 DNS
# 4. 优化 TCP 参数
```

## 实际应用场景

### 场景 1: 下载在线课程
```bash
python m3u8_downloader.py "https://course.example.com/lesson1.m3u8" \
  -H "Authorization: Bearer token" \
  -t 8 \
  --ffmpeg \
  -o ./courses/lesson1
```

### 场景 2: 批量下载
```bash
#!/bin/bash
# batch_download.sh
URLS=("url1" "url2" "url3")
for url in "${URLS[@]}"; do
    python m3u8_downloader.py "$url" -t 10 --ffmpeg
done
```

### 场景 3: Docker 部署
```dockerfile
FROM python:3.9-slim
RUN pip install aiohttp aiofiles pycryptodome
COPY m3u8_downloader.py /app/
WORKDIR /app
ENTRYPOINT ["python", "m3u8_downloader.py"]
```

```bash
docker build -t m3u8-downloader .
docker run -v $(pwd):/app/output m3u8-downloader "https://example.com/video.m3u8"
```

## 下一步

1. **阅读完整文档**: 查看 `README.md` 了解所有功能
2. **探索高级功能**: 尝试范围下载、自定义密钥等
3. **贡献代码**: 发现问题或有改进建议，欢迎提交 PR
4. **分享经验**: 告诉其他用户你的使用体验

## 获取帮助

- **文档**: 查看 `README.md` 和代码注释
- **Issue**: 在 GitHub 提交问题
- **社区**: 查看相关讨论和解决方案

---

**提示**: 开始前请确保您有权下载相关内容，并遵守相关网站的使用条款和版权法规。