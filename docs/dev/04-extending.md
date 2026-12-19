# 扩展与维护

本章面向改动 `fly_stick` 本身的场景：改哪一层、用哪些命令验证、公开 API 变化时要同步哪些文件、没有硬件时怎么测，以及设备描述的增删流程。所有路径相对仓库根，同一文件重复引用只写文件名与行号。

## 改动落在哪一层

| 想改的东西 | 文件 |
| --- | --- |
| Python 可见的方法与属性、参数默认值、错误映射 | `packages/fly_stick/src/wrapper/*.rs` |
| 状态值对象、按键模式、别名映射 | `packages/fly_stick/src/utils.rs` |
| 设备匹配、监控任务、去抖 | `packages/fly_stick/src/inner/device_pool.rs` |
| 单设备打开与事件解析、轴归一化 | `packages/fly_stick/src/inner/linux.rs`、`packages/fly_stick/src/inner/windows.rs` |
| TOML 字段与默认值 | `packages/fly_stick/src/inner/description.rs` |
| 模块导出清单 | `packages/fly_stick/src/lib.rs` |

分层关系与依赖方向见 [架构总览](/dev/components/fly_stick/01-architecture)。

## 开发与验证命令

包内命令以 `packages/fly_stick/justfile` 为准：

| 命令                | 内容                                               |
| ------------------- | -------------------------------------------------- |
| `just setup`        | `uv sync --group dev` + `maturin develop`          |
| `just fmt`          | `cargo fmt --all` + `clang-format` + `ruff format` |
| `just check`        | 格式、clippy（`-D warnings`）、ruff、mypy          |
| `just test`         | 依次跑下面的两个单项入口                           |
| `just _test-rust`   | `cargo test --all-features`                        |
| `just _test-python` | `maturin develop` + `pytest tests`                 |
| `just build`        | `maturin build --release`                          |
| `just pre-commit`   | `check test build`                                 |

`_test-rust` 与 `_test-python` 是私有单项入口。`just fmt` 和 `just check` 需要 clang-format，格式规则位于 `packages/fly_stick/.clang-format`。

改完 Rust 代码后必须重新 `maturin develop` 才能让 Python 看到新符号；`just _test-python` 与 `just setup` 都已经包含这一步。

## 公开 API 变化时的同步清单

新增或改动一个 Python 可见的对象，需要同时处理五处：

1. Rust 侧的 `#[pymethods]` （例如 `packages/fly_stick/src/utils.rs`）。
2. 手写存根 `packages/fly_stick/src/fly_stick/_core.pyi`：类、方法签名与 Google 风格的 docstring（`Args`/`Returns`/`Raises` 三段）。
3. `packages/fly_stick/src/fly_stick/__init__.py:7-16` 的导入与 `:18-27` 的 `__all__`。
4. `packages/fly_stick/tests/test_import.py:5-14` 的 `EXPECTED_PUBLIC_NAMES`，否则 `test_public_package_imports` （同文件 `:17-22`）会失败。
5. 重新生成接口参考，让声明与发布出去的页面保持一致。

存根同时是接口参考页的来源，增删成员后要重新生成；重生成命令与漂移检查见 `AGENTS.md`，公开对象的说明见 [接口参考](/dev/components/fly_stick/api)。

## 没有硬件时的验证

- Rust 用合成事件检查池生命周期、读取错误、按键边沿与去抖。HID 测试覆盖乱序字段、多报告、带符号轴和用途歧义。
- Python 测试检查导出、构造器、异步读取和设备配置。`tests/test_profiles.py` 逐份解析 TOML 并检查别名投影。
- `examples/describe_device.py --profile <路径>` 可离线查看映射；实机方向、端点和按键编号仍需用设备确认。

## 新增一份设备描述

1. 先在真机上读取枚举名称和路径：

   ```bash
   uv run python -c "import fly_stick; \
   print([(d.name, d.path) for d in fly_stick.fetch_connected_joysticks()])"
   ```

   Windows 的 `gameinput:` 标识与 Linux 的设备节点都应原样使用。

2. Linux 在 `devices/<厂商>/` 下添加一份 TOML；Windows 使用 `devices/windows/<厂商>/`。名称须与枚举结果完全一致。
3. 用 `PyJoystick.get_state()` 观察逐个操作的差分，填写平台对应的 code 与应用别名。需要静止首帧时按[设备描述契约](/dev/components/fly_stick/03-device-description-contract)填写 HID 用途。
4. 解析自检：

   ```bash
   uv run python -c "from fly_stick import DeviceDescription as D; \
   d = D.from_toml('devices/Thrustmaster/ta320.toml'); \
   print(d.device_name, len(d.axes), len(d.buttons), len(d.hats))"
   ```

   换成新文件的路径，再用 `just test` 检查配置。

5. 同名设备需分别指定不同的 `device_path`。在真机上核对初值、各轴方向和按键松开后的状态。

删除一份描述前，先确认没有引用：示例脚本与模型示例都用显式路径引用 `devices/` 下的文件。删除后对应的输入项会从该设备的 `build_state()` 里消失（`packages/fly_stick/src/inner/description.rs`），不影响其他描述。

## 依赖与构建的注意点

新增 crate 依赖写进 `packages/fly_stick/Cargo.toml:17-37`，测试专用依赖写进 `:39-40`。`pyo3` 同时启用了 `extension-module` 与 `abi3-py39` （同文件 `:20-26`），后者把编译 ABI 下限压到 CPython 3.9，与 `requires-python = ">=3.12"` （`packages/fly_stick/pyproject.toml:9`）是两件事，改其中一个不必改另一个。evdev 仅在 Linux 编译，Windows SDK 调用由 `packages/fly_stick/build.rs` 编译。maturin 的生成物与锁定依赖不做手工修改。
