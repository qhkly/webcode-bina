# Contributing

Follow the [Bina North Star](docs/NORTH-STAR.md) ([中文](docs/NORTH-STAR.zh-CN.md)) for language, storage, runtime, compiler and tooling decisions.

Start with a reproducible example, expected result and actual result. Discuss semantic changes before proposing broad syntax or storage changes. Run:
```sh
cargo test --locked -p binary-grammar-exp --test binaryc_cli --test wml_bootstrap
```
Keep tests synthetic. Do not include credentials, private data or production configuration. Preserve the core node + unlabeled directed link representation. Test both interpretation and native output for language features and reject invalid graphs. Performance claims need a baseline and reproducible measurement. Contributions are under the repository's MIT license.
