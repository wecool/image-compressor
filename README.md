# 图片压缩

按目标体积压缩图片的 Windows 桌面工具，使用 Rust 编写。拖入一张图片，设定大小上限，查看结果后另存。图片在本机处理。

## 下载

在仓库的 [Releases](../../releases) 页面下载名称以 `windows-x64.zip` 结尾的压缩包。解压后运行 `image-compressor.exe`。同名 `.sha256` 文件用于校验下载。

## 使用

1. 将一张 JPG、PNG 或 WebP 静态图片拖入窗口，也可以点「选择图片」或按 `Ctrl+O`。
2. 选择 `100 KB`、`200 KB`、`500 KB`、`1 MB` 预设，或直接输入 `0.5 MB` 等自定义体积。切换单位会换算当前数值。
3. 点「开始压缩」，查看实际体积、缩小比例和输出尺寸，再点「另存图片」。默认文件名为 `原文件名_压缩.原扩展名`。

目标体积是上限。`1 KB = 1,000 B`，`1 MB = 1,000,000 B`。原图已经达标时，程序直接复制文件内容。需要重编码时，JPEG 会先调节画质，PNG 和 WebP 保留透明度。体积仍超标时，程序按比例缩小图片。重编码会应用 EXIF 方向，并省略原文件的元数据。

## 从源码运行

使用 Windows x64、Rust stable MSVC 工具链和 Visual Studio C++ 构建工具。

```powershell
cargo run --locked
cargo test --locked
```

`.\package.ps1` 构建发布包。`.\clean.ps1 -WhatIf` 预览清理范围，`.\clean.ps1` 清理项目的 `target` 目录。

## 许可

项目采用 [MIT 许可证](LICENSE)。Windows 发行版的依赖和字体许可见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

[版本记录](CHANGELOG.md) · [发布步骤](RELEASING.md)
