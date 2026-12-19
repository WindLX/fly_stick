"""Profile contracts independent of the host OS, desktop session and hardware."""

from pathlib import Path

import pytest

from fly_stick import DeviceDescription, DeviceItem

DEVICES = Path(__file__).resolve().parents[1] / "devices"


def test_bundled_profiles_parse_and_project_by_alias() -> None:
    """Each platform uses its own codes. All declared keys survive projection."""
    linux = {p.relative_to(DEVICES) for p in DEVICES.glob("*/*.toml")}
    windows = DEVICES / "windows"
    win = {p.relative_to(windows) for p in windows.glob("*/*.toml")}
    assert len(linux & win) >= 7
    for path in DEVICES.rglob("*.toml"):
        desc = DeviceDescription.from_toml(str(path))
        snapshot = desc.build_state()
        assert desc.axes or desc.buttons or desc.hats, path
        for items, values in (
            (desc.axes, snapshot.get_alias_axes(desc)),
            (desc.buttons, snapshot.get_alias_buttons(desc)),
            (desc.hats, snapshot.get_alias_hats(desc)),
        ):
            assert set(values) == {i.alias or str(i.code) for i in items}, path


def test_usage_is_optional_and_independent_of_runtime_code(tmp_path: Path) -> None:
    """A second layout uses the same usage at two distinct collection paths."""
    path = tmp_path / "layout.toml"
    path.write_text(
        """device_name = "Two sticks"
axes = [
  {code=2, alias="left", hid_usage=[1, 0x30], hid_collection=3, hid_report_id=2},
  {code=0, alias="right", hid_usage=[1, 0x30], hid_collection=4, hid_report_id=2},
]
buttons = [{code=0}]
""",
        encoding="utf-8",
    )
    desc = DeviceDescription.from_toml(str(path))
    assert [
        (a.code, a.hid_usage, a.hid_collection, a.hid_report_id) for a in desc.axes
    ] == [
        (2, (1, 48), 3, 2),
        (0, (1, 48), 4, 2),
    ]
    assert desc.buttons[0].hid_usage is None
    assert DeviceItem(2, "left", hid_usage=(1, 48), hid_collection=3).hid_usage == (
        1,
        48,
    )
    with pytest.raises(ValueError, match="require hid_usage"):
        DeviceItem(2, hid_report_id=3)
    for invalid in ("hid_usage=[1]", "hid_usage=[1, 65536]", "hid_collection=1"):
        path.write_text("axes=[{code=1," + invalid + "}]", encoding="utf-8")
        with pytest.raises(ValueError):
            DeviceDescription.from_toml(str(path))


def test_gamepad_triggers_and_rudder_pedals_have_distinct_codes() -> None:
    """Do not collapse simultaneous analog controls into a difference axis."""
    root = DEVICES / "windows"
    for path in (root / "Microsoft X-Box 360").glob("*.toml"):
        desc = DeviceDescription.from_toml(str(path))
        axes = {a.alias: a.code for a in desc.axes}
        assert (axes["ABS_Z"], axes["ABS_RZ"]) == (2, 5)
    desc = DeviceDescription.from_toml(str(root / "Thrustmaster/twcs_with_tfrp.toml"))
    assert len(desc.axes) == 8
    assert {"left brake", "right brake", "rudder_pedal"} <= {a.alias for a in desc.axes}
