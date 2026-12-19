# 更新记录

## 0.2.0

- 新增 Windows x64 wheel。Python 3.12+ 可运行 `python -m pip install fly-stick==0.2.0`。Windows 使用系统 GameInput v0，请在已登录的桌面会话运行。Linux 保留 evdev 接口和原有配置。
- Windows 通用控制器和标准游戏手柄沿用同一套 Python API。左右扳机独立，方向帽拆分为 X/Y 两个分量。拔出时设备池抛出 `OSError`，重新连接后调用 `await pool.reset()` 恢复。
- 新设备通过 TOML 配置。可选的 `hid_usage` 让设备池在初始化时读取静止位置；相同用途可按报告 ID 或链接集合消歧。未配置的输入在首次变化前使用默认值。
- [Windows 配置目录](https://github.com/WindLX/fly_stick/tree/v0.2.0/devices/windows)提供七份配置。T.16000M 已实测静止首帧、四轴、扳机、八向帽和热拔插，其余六份是模板，使用前请核对设备名称、编号与方向。

## 0.1.2

- 修复设备池异步读取的竞态：前一次 `fetch()` 对应的 Python Future 尚未结束时，新的 `fetch()` 继续被拒绝，避免 Rust 等待槽释放后两个未完成请求互相覆盖。`fetch_nowait()` 仍使用独立读取进度。
- 设备池的 `fetch()` 与 `fetch_nowait()` 返回各逻辑设备的完整状态快照；`PyJoystick.get_state()` 仍返回单次读取的事件差分。`Hold` 保持按钮物理状态，`Trigger` 为每个读取入口单独交付按下脉冲。
- 设备池构造参数名统一为 `button_mode`，可读写属性也为 `button_mode`。将 `PyDevicePool(..., btn_mode=...)` 改为 `PyDevicePool(..., button_mode=...)`；旧关键字不再接受。默认模式仍为 `DeviceButtonMode.hold()`。
