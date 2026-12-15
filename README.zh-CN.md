# WebCode Bina（比娜）

[官方网站](https://bina.qhkly.com/)

**简单、正确、可演化。**

**AI 时代最佳编程语言** — Bina 的设计目标。

将传统指针从内存地址引用升级为与存储位置无关的节点引用，以统一的二元网络表达数据、关系和程序，支持原生持久化，既是编程语言，也是可进化的数据库。让 AI 更容易理解、编写和修改程序，降低开发复杂度，加快软件迭代速度。

[English](README.md) · [设计初衷](docs/DESIGN.zh-CN.md) · [路线图](ROADMAP.md) · [语言参考](docs/LANGUAGE.md)

首次公开预览：2026 年 12 月 13 日，v0.1.0-alpha.1。

为什么现实世界能够不断变化，而我们的程序、数据库结构和类型定义却难以同步演化？Bina 希望用节点和无标签的有向二元连接统一表达程序、数据、类型与上下文。文本代码是方便人类使用的表达，持久化二元图可以直接被检查、编译和执行。AI 可以参与构建网络，但不替代确定性的编译器。

当前已经实现 Int、Bool、不可变局部变量、词法作用域、算术、相等和条件表达式，以及从持久化图生成原生可执行文件。完整函数、闭包、类、包、HTTP、FFI、MCP、IDE 与完整自举仍在研发路线图中。

## 用熟悉的技术理解 Bina

可以把 Bina 理解为一门自带数据库、面向人类与 AI 的编程语言。

- **像源代码一样：** 二元持久化网络就是程序本体，文本只是方便人类阅读的表达形式。WebCode AI Studio 是 Bina 的首个集成开发环境，AI 通过 MCP 直接维护每个工程独立的网络。
- **像 Node.js 一样运行：** 程序网络随软件发布，由 Bina 运行时加载。获得授权的人或 AI 可以修改网络、验证、保存并运行新版，实现软件持续演化。
- **像 Rust 一样编译：** 将程序网络编译为原生二进制，不必发布原始源网络。交付后不能直接编辑原程序网络，但可以通过新版二进制和兼容的数据迁移升级。
- **像编程语言与数据库二合一：** 类、属性、关系只定义一次，不再分别维护 ORM 映射和 SQL 表。目标是让同一引擎原生持久化业务数据，既可嵌入程序，也可作为 Docker 数据库服务。
- **像真实软件工程一样验收：** 以网页版商城 Demo 验证通过 MCP 修改程序、运行或编译，以及重启和兼容升级后业务数据仍然可用。

这些比喻用于解释架构，不代表兼容 Node.js 或 Rust。两种发布方式的目标均包含原生数据持久化，程序源网络与实际业务数据分开管理。当前 alpha 只实现了部分能力，详见[路线图](ROADMAP.md)。

## 目标：自带数据库能力的编程语言

Bina 本身原生支持持久化是我们的目标：类、属性、实例、关系及业务逻辑使用同一种二元表达，不需要传统 ORM 映射和独立维护关系表。通过类型检查、版本化迁移和事务保护，让程序与持久化数据共同演化。统一存储引擎既可嵌入程序，也可作为 Docker 数据库服务独立运行；网络发布和原生二进制发布均保留数据持久化能力。

商城和编译器自举并行开发。[本地商城示例](examples/mall/README.md)用模拟交易检验字节处理、库存和订单持久化。编译器逐步用 Bina 实现，最终要能脱离 Rust 编译器连续构建自身并编译商城。当前仍需 Rust 生成和检查通用程序图。[原生持久化设计](docs/PERSISTENCE.md) · [路线图](ROADMAP.md)

安装当前稳定 Rust 工具链和系统链接器，然后运行：
```sh
git clone https://github.com/qhkly/webcode-bina.git
cd webcode-bina
cargo install --locked --path crates/binary-grammar-exp --bin bina
bina check examples/binary-programming/variables.bina
bina run examples/binary-programming/variables.bina
bina store examples/binary-programming/variables.bina demo-store
bina build demo-store demo
./demo
```
输出 42。在 Windows 上使用 demo.exe。请使用新的存储目录和输出路径。本版仅在 macOS ARM64 完成实机验证，跨平台 CI 已配置，尚不承诺生产安全或性能。语言使用 MIT 开源许可，AI Studio 独立商业化。欢迎参与设计与测试。

## WebCode 产品生态

三个独立产品，共同服务 AI 时代的软件研发：

- [**WebCode Bina**](https://bina.qhkly.com/) — AI 时代最佳编程语言。让 AI 更容易理解、编写和修改程序，加快软件迭代。
- [**WebCode AI Studio**](https://ai-studio.qhkly.com/) — AI 时代最佳编程 IDE。Bina 的首个 IDE（集成研发中），通过多智能体协作放大个人研发能力。
- [**WebClaw**](https://webclaw.qhkly.com/) — AI 时代最佳个人操作系统。为每个人的 AI 提供独立、安全、可自主操作的电脑。
