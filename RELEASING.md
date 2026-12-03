# GitHub 发布步骤

## 仓库信息

| 字段 | 内容 |
| --- | --- |
| 仓库名 | `image-compressor` |
| 描述 | Rust 编写的 Windows 图片压缩工具，支持拖拽和按目标体积压缩 JPG、PNG、WebP。 |
| Topics | `rust`、`windows`、`image-compression`、`desktop-app` |

## 提交源码

在 GitHub 创建空仓库，将下列地址替换为仓库的实际地址。首次发布时，在项目目录执行以下命令。

```powershell
git init -b main
git add .
git commit -m "Initial release"
git remote add origin https://github.com/YOUR-USERNAME/image-compressor.git
git push -u origin main
```

`.gitignore` 已排除 `target` 和 `dist`。GitHub Actions 会在 `main` 的推送和拉取请求中检查格式、测试并构建 Windows 包。

## 发布 v0.1.0

1. 在项目目录运行 `.\package.ps1`，在 `dist` 中取得 ZIP 和校验文件。也可在 GitHub Actions 手动运行 **Windows** 工作流并下载 `windows-release` 产物。
2. 在仓库的 **Releases** 页面新建发行版，为 `main` 选择标签 `v0.1.0`，标题填写 `图片压缩 v0.1.0`。说明可使用 [版本记录](CHANGELOG.md#v010) 中的对应条目。
3. 添加 `image-compressor-v0.1.0-windows-x64.zip` 和同名的 `.sha256` 文件，然后发布。 [GitHub 发行版文档](https://docs.github.com/en/repositories/releasing-projects-on-github/managing-releases-in-a-repository#creating-a-release)

后续版本需更新 `Cargo.toml` 中的版本、运行 `cargo check` 同步 `Cargo.lock`，并补充版本记录。依赖变动时同步更新第三方许可清单。
