# Czkawka ImgPlus

Czkawka ImgPlus 是基于 [Czkawka](https://github.com/qarmin/czkawka) 的 Windows 分支，保留上游完整的清理工具集，
并增加了面向图片整理和比对的工具与操作方式。

> **这是分支版本，不是官方 Czkawka。** 官方项目是 [qarmin/czkawka](https://github.com/qarmin/czkawka)。
> 本分支与上游作者无关，上游项目不为其提供支持。

维护目标是 Windows 便携包：解压后直接运行，无需安装。本项目提供 Krokiet 桌面界面
（`czkawka-imgplus.exe`）和命令行界面（`czkawka-imgplus-cli.exe`）。

GTK 前端、Android 应用以及非 Windows 平台的发布产物不由本项目维护。

## 本分支新增的功能

### 新增工具

- **相似图像（AntiDupl）**：独立标签页，用来比较内容相似但未必完全相同的图片。
  - 结果可在列表和缩略图网格之间切换，缩略图大小可调。
  - 比对页面可选择横向或纵向布局，支持缩放和拖动，并可切换差异、分屏、叠加显示。
  - 详情区显示两张图片的差异值、文件大小、分辨率、块效应和模糊度，并给出建议保留哪一张。
  - 支持批量浏览分组和组内两两组合，键盘和按钮都能切换。
  - 操作键 `1` 到 `6` 分别对应：删除左图、删除右图、两张都删、用左图替换右图、忽略当前对、
    用右图替换左图。按键可以自定义。
  - 删除、替换和忽略都可以撤销和重做；删除的文件最终移入系统回收站，忽略的对会被记住。
  - 可以设置哪些路径互相比较（路径分组），并保存、加载不同的路径配置。
  - 扫描历史会保留最近若干次扫描，可查看、加载、删除或按原设置重新运行。
  - 可选检测旋转和镜像后的重复图片。

- **带二维码的图像**：找出画面里包含二维码的图片，先按二维码内容分组，同一内容里再按画面相似度细分。
  - 既能扫描普通图片，也能扫描漫画压缩包：`.zip`、`.jar`、`.cbz`、`.7z`、`.cb7`、`.rar`、`.cbr`。
    压缩包格式按内容识别，不依赖扩展名。
  - 压缩包扫描是只读的。结果默认按压缩包分组，也可以开启同一压缩包内或跨压缩包的页面比较。
  - 可以勾选压缩包里的页面并删除：删除前会显示改写计划和所需空间，ZIP 会重写并校验后替换，
    旧包移入回收站；RAR 和 7z 源会转换为 ZIP/CBZ。删除后结果原地刷新，不需要重新扫描。
  - 支持按列对整组结果排序。
  - 重复扫描同一批压缩包时会复用未变化页面的已有结果，减少重复处理。

### 界面与操作改进

- **缩略图网格视图**：相似图像、相似图像（AntiDupl）和带二维码的图像结果页都提供列表/网格切换。
- **统一的结果选择方式**：列表和网格都支持 Ctrl/Shift 点选、鼠标框选、对整组结果右键操作，以及键盘导航。
- **可调整的路径面板**：底部的包含/排除路径面板可以拖动调整高度。
- **独立的应用标识**：窗口标题和设置、缓存目录都与上游分开，不会和已安装的上游 Krokiet 混在一起。

## 上游已有的功能（全部保留）

以下上游工具在本分支中仍然可用，行为与上游一致：

- **重复文件**：按文件名、大小或哈希查找重复文件
- **空文件夹**、**空文件**、**临时文件**
- **大文件**：找出指定位置中最大的若干个文件
- **相似图像**：找出不完全相同但相似的图片
- **相似视频**：查找视觉相似的视频
- **重复音乐**：按标签或内容查找相似音乐
- **无效的符号链接**、**损坏的文件**、**错误的扩展名**、**不规范的名称**
- **EXIF 移除器**：移除多种文件类型的 EXIF 元数据
- **视频优化器**：裁剪静态部分并把视频转换为更高效的格式

命令行界面保留上游的全部功能；本分支新增的相似图像（AntiDupl）和带二维码的图像两个工具只在
Krokiet 桌面界面中提供。

## 设置与缓存

本分支使用独立的应用名：

- Windows 设置：`%APPDATA%\Qarmin\Czkawka ImgPlus\config`
- Windows 缓存：`%LOCALAPPDATA%\Qarmin\Czkawka ImgPlus\cache`

显式设置的 `CZKAWKA_CONFIG_PATH` 和 `CZKAWKA_CACHE_PATH` 仍然优先。AntiDupl 的扫描历史在程序目录可写时
保存到 `<exe>/history/similar_images_antidupl/`，否则保存到缓存目录。

## 从源码构建

Windows 构建需要 Rust 1.99.0（MSVC 目标）、Visual Studio Build Tools（含 C++ 工作负载）和 Windows SDK；
视频工具还需要 `PATH` 中有 `ffmpeg` 和 `ffprobe`。

```powershell
cargo build --release --bin krokiet --bin czkawka_cli
```

质量检查：

```powershell
just fix
cargo test -p czkawka_core -p krokiet
```

## 更多文档

- `docs/build.md`：本地构建、安装与测试命令
- `docs/release.md`：发布标识与打包流程
- `docs/features/`：本分支功能的规格与测试说明

## 致谢与许可

Czkawka ImgPlus 基于 qarmin 和各位贡献者开发的 Czkawka。许可安排沿用上游项目，详见下方上游 README 的
License 一节。

---

## 上游 README（原样复制）

以下内容从上游 [qarmin/czkawka](https://github.com/qarmin/czkawka) 的 README 原样复制（原文为英文），
仅作参考。因为是纯复制，它可能与本项目的实际情况不符：其中描述的功能、支持平台、链接、支持渠道和捐赠信息
并不一定适用于 Czkawka ImgPlus。

<div align="center"><img src="https://github.com/user-attachments/assets/f5e4b290-d001-4cf4-9f52-dab65a30e441" alt="krokiet_logo" width="600" /></div>
     
**Krokiet** ((IPA: [ˈkrɔcɛt]), "croquette" in Polish) new generation GUI frontend, simple, multiplatform, fast and free app to remove unnecessary files from your computer.


<div align="center"><img src="https://user-images.githubusercontent.com/41945903/102616149-66490400-4137-11eb-9cd6-813b2b070834.png" alt="czkawka_logo" width="600" /></div>

**Czkawka** (_tch•kav•ka_ (IPA: [ˈʧ̑kafka]), "hiccup" in Polish) older gtk4 GUI frontend, superseded by Krokiet. **Version 12.0 is the last released version** - no new binaries will be provided. New users and existing users are encouraged to switch to Krokiet.

<div align="center"><img src="https://github.com/user-attachments/assets/ed6dfeea-a984-49e8-a621-8d6ae521c760" alt="cedinia_logo" width="600" /></div>

**Cedinia** - Android touch friendly GUI frontend for Czkawka Core, built with Slint.

## Features

- **Written in memory-safe Rust** - almost 100% unsafe code free
- **Amazingly fast** - due multithreading and efficient algorithms
- **Free, Open Source without any ads**
- **Multiplatform** - runs on Linux, Windows, macOS, FreeBSD, x86, ARM, RISC-V and even Android
- **Cache support** - second and further scans should be much faster than the first one
- **Easy to run, easy to compile** - minimal runtime and build dependencies, portable version available
- **CLI frontend** - for easy automation
- **GUI frontend** - Krokiet, built with the Slint framework
- **Core library** - allows to reuse functionality in other apps
- **Android app** - touch-friendly frontend for Android devices
- **No spying** - Czkawka does not have access to the Internet, nor does it collect any user information or statistics
- **Multilingual** - support multiple languages like Polish, English or Italian
- **Multiple tools to use**:
    - **Duplicates** - Finds duplicates based on file name, size or hash
    - **Empty Folders** - Finds empty folders with the help of an advanced algorithm
    - **Big Files** - Finds the provided number of the biggest files in given location
    - **Empty Files** - Looks for empty files across the drive
    - **Temporary Files** - Finds temporary files
    - **Similar Images** - Finds images which are not exactly the same (different resolution, watermarks)
    - **Similar Videos** - Looks for visually similar videos
    - **Same Music** - Searches for similar music by tags or by reading content and comparing it
    - **Invalid Symbolic Links** - Shows symbolic links which point to non-existent files/directories
    - **Broken Files** - Finds files that are invalid or corrupted
    - **Bad Extensions** - Lists files whose content not match with their extension
    - **Exif Remover** - Removes Exif metadata from various file types
    - **Video Optimizer** - Crops from static parts and converts videos to more efficient formats
    - **Bad Names** - Finds files with names that may be not wanted (e.g., containing special characters)

![Krokiet](https://github.com/user-attachments/assets/3cc7ec6a-3d6a-42cb-9d33-4b0f0c547af6)

![Czkawka](https://github.com/user-attachments/assets/b0409515-1bec-4e13-8fac-7bdfa15f5848)

Changelog about each version can be found in [CHANGELOG.md](Changelog.md).

New releases can be found in [Github releases](https://github.com/qarmin/czkawka/releases) and nightly builds also in [Nightly releases](https://github.com/qarmin/czkawka/releases/tag/Nightly)

You can read more about the 12.1 release, its new features, and the issues that were fixed in the following articles:
- English article - https://medium.com/@qarmin/krokiet-czkawka-12-0-6fa09c43c3b9
- Polish article - https://medium.com/@qarmin/krokiet-czkawka-12-0-c5dad2116793

## Usage, installation, compilation, requirements, license

Each tool uses different technologies, so you can find instructions for each of them in the appropriate file:

- [Krokiet GUI (Slint frontend)](krokiet/README.md)</br>
- [Czkawka GUI (legacy GTK frontend, no longer released)](czkawka_gui/README.md)</br>
- [Czkawka CLI](czkawka_cli/README.md)</br>
- [Czkawka Core](czkawka_core/README.md)</br>
- [Cedinia](cedinia/README.md)</br>

## Comparison to other tools

In this comparison remember, that even if app have same features they may work different(e.g. one app may have more
options to choose than other).

|                           |   Krokiet   |   Czkawka   | Cedinia | FSlint |     DupeGuru      |  Bleachbit  |
|:-------------------------:|:-----------:|:-----------:|:-------:|:------:|:-----------------:|:-----------:|
|         Language          |    Rust     |    Rust     |  Rust   | Python |   Python/Obj-C    |   Python    |
|  Framework base language  |    Rust     |      C      |  Rust   |   C    | C/C++/Obj-C/Swift |      C      |
|         Framework         |    Slint    |    GTK 4    |  Slint  | PyGTK2 | Qt 5 (PyQt)/Cocoa |   PyGTK3    |
|            OS             | Lin,Mac,Win | Lin,Mac,Win | Android |  Lin   |    Lin,Mac,Win    | Lin,Mac,Win |
|     Duplicate finder      |      ✔      |      ✔      |    ✔    |   ✔    |         ✔         |             |
|        Empty files        |      ✔      |      ✔      |    ✔    |   ✔    |                   |             |
|       Empty folders       |      ✔      |      ✔      |    ✔    |   ✔    |                   |             |
|      Temporary files      |      ✔      |      ✔      |    ✔    |   ✔    |                   |      ✔      |
|         Big files         |      ✔      |      ✔      |    ✔    |        |                   |             |
|      Similar images       |      ✔      |      ✔      |    ✔    |        |         ✔         |             |
|   Similar videos(audio)   |      ✔      |      ✔      |    ✔    |        |                   |             |
|  Similar videos(frames)   |      ✔      |      ✔      |         |        |                   |             |
|  Music duplicates(tags)   |      ✔      |      ✔      |    ✔    |        |         ✔         |             |
| Music duplicates(content) |      ✔      |      ✔      |    ✔    |        |                   |             |
|     Invalid symlinks      |      ✔      |      ✔      |         |   ✔    |                   |             |
|       Broken files        |      ✔      |      ✔      |    ✔    |        |                   |             |
| Invalid names/extensions  |      ✔      |      ✔      |    ✔    |   ✔    |                   |             |
|       Exif cleaner        |      ✔      |             |    ✔    |        |                   |             |
|      Video optimizer      |      ✔      |             |         |        |                   |             |
|         Bad Names         |      ✔      |             |    ✔    |        |                   |             |
|      Names conflict       |             |             |         |   ✔    |                   |             |
|    Installed packages     |             |             |         |   ✔    |                   |             |
|          Bad ID           |             |             |         |   ✔    |                   |             |
|   Non stripped binaries   |             |             |         |   ✔    |                   |             |
|   Redundant whitespace    |             |             |         |   ✔    |                   |             |
|     Overwriting files     |             |             |         |   ✔    |                   |      ✔      |
|     Portable version      |      ✔      |      ✔      |         |        |                   |      ✔      |
|    Multiple languages     |      ✔      |      ✔      |    ✔    |   ✔    |         ✔         |      ✔      |
|       Cache support       |      ✔      |      ✔      |    ✔    |        |         ✔         |             |
|   In active development   |     Yes     |    No**     | Yes***  |   No   |  No<sup>*</sup>   |     Yes     |

<p><sup>*</sup> Few small commits added recently and last version released in 2023</p> 
<p><sup>**</sup> Czkawka GTK 12.0 was the last released version - no new binaries, packages or crates.io releases will be provided; the code is only checked to compile in CI</p>
<p><sup>***</sup> Cedinia is an android app, video tools are not available due missing ffmpeg in Android</p>

## Other apps

There are many similar applications to Czkawka on the Internet, which do some things better and some things worse:

### GUI

- [DupeGuru](https://github.com/arsenetar/dupeguru) - Many options to customize
- [FSlint](https://github.com/pixelb/fslint) - A little outdated, but still have some tools not available in Czkawka
- [AntiDupl.NET](https://github.com/ermig1979/AntiDupl) - Shows a lot of metadata of compared images
- [Video Duplicate Finder](https://github.com/0x90d/videoduplicatefinder) - Finds similar videos(surprising, isn't it)

### CLI

Due to limited time, the biggest emphasis is on the GUI version so if you are looking for really good and feature-packed
console apps, then take a look at these:

- [Fclones](https://github.com/pkolaczk/fclones) - One of the fastest tools to find duplicates; it is written also in
  Rust
- [Rmlint](https://github.com/sahib/rmlint) - Nice console interface and also is feature packed
- [RdFind](https://github.com/pauldreik/rdfind) - Fast, but written in C++ ¯\\\_(ツ)\_/¯


## Projects using Czkawka

Czkawka exposes its common functionality through a crate called **`czkawka_core`**, which can be reused by other projects.

It is written in Rust and is used by all Czkawka frontends (`czkawka_gui`, `czkawka_cli`, `krokiet`, `cedinia`).

It is also used by external projects, such as:

- **Czkawka Tauri** - https://github.com/shixinhuang99/czkawka-tauri - A Tauri-based GUI frontend for Czkawka.
- **page-dewarp** - https://github.com/lmmx/page-dewarp - A library for dewarping document images using a cubic sheet model.

Bindings are also available for:

- **Python** - https://pypi.org/project/czkawka/

Some projects work as wrappers around `czkawka_cli`. Without directly depending on `czkawka_core`, they allow simple scanning and retrieving results in JSON format:

- **Schluckauf** - https://github.com/fadykuzman/schluckauf

## Thanks

Big thanks to Pádraig Brady, creator of fantastic FSlint, because without his work I wouldn't create this tool.

Thanks also to all the people who contributed to the project in every possible way

Also, I really appreciate work of people that create crates on which Czkawka is based and for that I try to report bugs to make it even better.

## How to help?

- **Creating issues** - Mainly related to bugs, oddly behaving functionality, etc. As you can see from the issue tracker, there are plenty of ideas for new features, but most of them are either difficult to implement or not aligned with the vision of the project, which evolves slightly over time.
- **Creating pull requests** - Bug fixes are of course very welcome. Regarding new features, it is best to consult with me before implementing them to confirm they align with the project vision. A POC implemented in Rust as external script/project would be useful, especially for more complex features, to ensure there are no technical limitations.
- **Updating translations** - The project uses the Crowdin platform, where translations can be created and updated. In the case of a new release and missing translations, I use machine translation, which is often inaccurate, so updating translations is highly appreciated.
- **Creating packages for various platforms** - Due to the difficulties related to adding and maintaining support for each new platform, such as learning package formats like deb or rpm, creating installers and packages, I decided to mainly focus on providing prebuilt binaries. However, having the project available in distribution repositories or in projects such as Chocolatey, Homebrew or Winget would be beneficial for users who prefer centralized repositories.
- **Creating articles, videos, tutorials, etc.** - Any material that helps people better understand this program and its capabilities is welcome.
- **Recommending it to friends, family, coworkers, etc.** - This is probably the simplest way to help the project become even more popular, which gives me motivation to continue developing the program. Here are a few example ways to naturally mention this program in a regular conversation:

**S** - Someone  
**Y** - You  

### Situation 1:

- **S** - Hey Anon, I have a lot of junk on my disk, what should I do?
- **Y** - Download Krokiet/Czkawka. They are completely free and works on almost every system.
- **S** - Thanks man!

### Situation 2:

- **S** - I am so thirsty...
- **Y** - Have you heard about Krokiet/Czkawka?
- **S** - Wait, what?
- **Y** - Krokiet and Czkawka, in case you did not know, let you clean unnecessary files from your disk. They are completely free...
- **S** - That is nice, but I am thirsty...
- **Y** - ...they work on Windows, Linux and macOS, and some people even port them to FreeBSD and Android...


## AI Policy
The vast majority of the code in this project was written by me (qarmin) without using AI. However, as AI tools have improved and can significantly simplify development and reduce boilerplate, I see no reason to forbid their use. I have also added a AGENTS.md file to the repo to make it easier to provide AI tools with context about the project’s style and code structure.

That said, every pull request, whether created with AI or not, must meet proper quality standards. The author must be able to clearly explain what the code does, without relying on AI for that explanation. I manually review every PR and test each change, so the risk of incorrect code slipping through is low. Still, to avoid wasting time, please refrain from submitting AI Slop PRs.

## Officially Supported Projects
Only this repository, [prebuild-binaries](https://github.com/qarmin/czkawka/releases), projects on [crates.io](https://crates.io/crates/czkawka_cli) and [flathub](https://flathub.org/apps/com.github.qarmin.czkawka) are directly maintained by me.  

Czkawka does not have an official website, so do not trust any sites that claim to be the official one.  

If you use packages from unofficial sources, make sure they are safe.

## License

The entire code in this repository is licensed under the [MIT](https://mit-license.org/) license.

All images and audio files are licensed under the [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) license.

The Czkawka GTK GUI and CLI applications are licensed under the [MIT](https://mit-license.org/) license, while the Krokiet and Cedinia(due Slint license requirements) are licensed under the [GPL-3.0-only](https://www.gnu.org/licenses/gpl-3.0.en.html) license.

## Donations

If you are using the app, I would appreciate a donation for its further development, which can be
done [here](https://github.com/sponsors/qarmin).

