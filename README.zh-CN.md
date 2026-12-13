# WebCode Bina（比娜）

**简单、正确、可演化。** 面向人类与 AI 的图原生编程语言。

[English](README.md) · [设计初衷](docs/DESIGN.zh-CN.md) · [路线图](ROADMAP.md) · [语言参考](docs/LANGUAGE.md)

首次公开预览：2026 年 12 月 13 日，v0.1.0-alpha.1。

为什么现实世界能够不断变化，而我们的程序、数据库结构和类型定义却难以同步演化？Bina 希望用节点和无标签的有向二元连接统一表达程序、数据、类型与上下文。文本代码是方便人类使用的表达，持久化二元图可以直接被检查、编译和执行。AI 可以参与构建网络，但不替代确定性的编译器。

当前已经实现 Int、Bool、不可变局部变量、词法作用域、算术、相等和条件表达式，以及从持久化图生成原生可执行文件。完整函数、闭包、类、包、HTTP、FFI、MCP、IDE 与完整自举仍在研发路线图中。

## 目标：自带数据库能力的编程语言

Bina 本身原生支持持久化是我们的目标：类、属性、实例、关系及业务逻辑使用同一种二元表达，不需要传统 ORM 映射和独立维护关系表。通过类型检查、版本化迁移和事务保护，让程序与持久化数据共同演化。统一存储引擎既可嵌入程序，也可作为 Docker 数据库服务独立运行；网络发布和原生二进制发布均保留数据持久化能力。

以订单系统逐步演化为完整商城作为第一版验收目标，先验证真实业务、事务与数据演化，再逐步实现自举。以上为研发目标，并非当前版本已经具备的功能。[原生持久化设计](docs/PERSISTENCE.md) · [路线图](ROADMAP.md)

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
