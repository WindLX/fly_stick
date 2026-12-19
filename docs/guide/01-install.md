# 安装 fly_stick

`fly_stick` 是 Linux evdev 与 Windows GameInput v0 操纵杆输入的 Rust/PyO3 扩展：打开设备、维护事件状态机都在 Rust 侧，包内没有 Python 业务逻辑，`src/fly_stick/__init__.py` 只把扩展模块 `fly_stick._core` 的公开名字再导出（`packages/fly_stick/src/fly_stick/__init__.py:7-27`）。发行名是 `fly-stick`，导入名是 `fly_stick`，两者不同，安装和 `import` 时不要混用。

## 环境前提

- Linux 使用 evdev；Windows x64 需要系统提供 GameInput v0，并在已登录的桌面会话运行。后台 SSH 服务与交互桌面不属于同一会话。
- Python 3.12 及以上（`packages/fly_stick/pyproject.toml:9`）。
- 从源码安装需要 Rust 工具链与 `uv`：`just setup` 的两条命令分别依赖它们（`packages/fly_stick/justfile:6-8`）。
- Linux 当前用户对目标设备节点有读权限。设备在 `Device::open` 处打开（`packages/fly_stick/src/inner/linux.rs`），该调用返回的 `std::io::Error` 由 PyO3 按 `ErrorKind` 映射，权限不足对应 `PermissionError` （PyO3 0.28.2 的 `src/err/impls.rs`，由 `packages/fly_stick/Cargo.toml:23-26` 引入）。
- Windows 从源码构建需 MSVC 与含 `GameInput.h` 的 Windows SDK；安装预编译 wheel 不需要编译工具（`packages/fly_stick/build.rs`）。

## 发行名与导入名

| 名字 | 值 | 依据 |
| --- | --- | --- |
| 发行名 | `fly-stick` | `packages/fly_stick/pyproject.toml:2` |
| 导入名 | `fly_stick` | `packages/fly_stick/src/fly_stick/__init__.py:7` |
| 扩展模块 | `fly_stick._core` | `packages/fly_stick/pyproject.toml:17` |
| wheel 来源目录 | `src` + 包 `fly_stick` | `packages/fly_stick/pyproject.toml:18-21` |

wheel 的 ABI 标签是 `abi3`，下限定在 CPython 3.9（`packages/fly_stick/Cargo.toml:20-26` 的 `abi3-py39` 特性）；它与安装约束 `requires-python >=3.12` 相互独立，低 ABI 下限只影响 wheel 的兼容面。

## 从 PyPI 安装

```bash
uv add fly-stick        # 写进项目依赖
pip install fly-stick   # 不用 uv 时
```

安装本地 Windows 构建时，用 `python -m pip install <wheel文件路径>` 指定 `win_amd64.whl` 文件。

安装后立即验证导出面：

```bash
python -c "import fly_stick; print(fly_stick.__all__)"
```

`__all__` 一共 8 个名字（`packages/fly_stick/src/fly_stick/__init__.py:18-27`），仓库里的 Python 测试断言它与模块实际导出一致（`packages/fly_stick/tests/test_import.py:5-22`）。

Windows 下可运行 `python -c "import fly_stick as f; print([d.name for d in f.fetch_connected_joysticks()])"` 检查交互会话中的可见设备。

## 从源码安装

```bash
cd packages/fly_stick
just setup
```

`just setup` 依次执行 `uv sync --group dev` 与 `uv run maturin develop`。包本身没有 Python 运行时依赖（`packages/fly_stick/pyproject.toml`）。Windows PowerShell 可直接执行这两条命令。

在源码树里核实：

```bash
uv run python -c "import fly_stick; print(fly_stick.__all__)"
uv run python -c "from fly_stick import fetch_connected_joysticks; \
print(len(fetch_connected_joysticks()))"
```

### 没有硬件时能验证到什么

- `just _test-rust` 运行 Rust 单元测试，包括合成事件、HID 报告与设备池生命周期。
- `just _test-python` 重建扩展后验证 Python 接口、异步操作和设备配置。
- `fetch_connected_joysticks()` 没有可读设备时返回空列表；Windows 初始化 GameInput 失败时抛出 `OSError`（`packages/fly_stick/src/utils.rs`）。

## 在模型示例里安装

fr_gtm、fr_f16 与 fr_evtol 三个模型仓各自提供 `setup-stick`，以 fr_gtm 为例（`models/fr_gtm/justfile:23-26`）：

```bash
cd models/fr_gtm
just setup-stick
```

该 recipe 执行：

```bash
uv run --with-editable ../../packages/fly_stick \
  --with-editable ../../packages/fly_ruler_proto/bindings/python \
  python -c "import fly_stick, fly_ruler_proto_python"
```

也就是把这两个包以 editable 方式临时加入一次 `uv run` 的环境，并当场用导入语句确认可用；它不会把 `fly-stick` 写进模型仓的持久依赖。装好后按模型仓的示例入口运行，用法见[模型集成](/guide/components/fly_stick/06-model-integration)。

## 相关页面

- [枚举设备](/guide/components/fly_stick/02-enumerate-devices)
- [设备描述](/guide/components/fly_stick/03-device-description)
- [排障](/guide/components/fly_stick/07-troubleshooting)
- [API 参考](/api/fly_stick/)
