"""Plants faults in a copy of the Windows bindings and expects headers.py to report each one.

    python tools/windows/test_headers.py

Run it after a change to headers.py: a comparison that lets one of these pass is too loose.
"""

import re
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import headers
from published import FORK, Unsupported

D3D12, DXGI = "Graphics/Direct3D12.rs", "Graphics/Dxgi.rs"
WINDOWS, INPUT, FOUNDATION = "UI/WindowsAndMessaging.rs", "UI/Input.rs", "Foundation.rs"

# What is wrong, where, the text, what it becomes, and what the report has to name.
FAULTS = [
    (
        "two fields swapped",
        D3D12,
        r"(pub struct D3D12_RESOURCE_DESC1 \{.*?)(    pub DepthOrArraySize: u16,\n)(    pub MipLevels: u16,\n)",
        r"\1\3\2",
        "field D3D12_RESOURCE_DESC1.MipLevels",
    ),
    (
        "a field of another type",
        D3D12,
        r"(pub struct D3D12_HEAP_DESC \{\n    pub SizeInBytes: )u64",
        r"\1i64",
        "field D3D12_HEAP_DESC.SizeInBytes",
    ),
    (
        "no field, but its gap",
        D3D12,
        r"(pub struct D3D12_DEPTH_STENCIL_DESC1 \{.*?)    pub StencilWriteMask: u8,\n",
        r"\1",
        "field D3D12_DEPTH_STENCIL_DESC1.StencilWriteMask",
    ),
    (
        "another alignment",
        D3D12,
        r"#\[repr\(C\)\](\n#\[derive\([^\n]*\n(?=pub struct D3D12_VIEWPORT ))",
        r"#[repr(C, align(16))]\1",
        "record D3D12_VIEWPORT",
    ),
    (
        "no fields at all",
        "Media/Audio.rs",
        r"(pub struct WAVEFORMATEX \{\n).*?\n\}",
        r"\1}",
        "WAVEFORMATEX has no fields",
    ),
    (
        "another id",
        D3D12,
        r"ID3D12Fence_Vtbl, 0x0a753dcf",
        "ID3D12Fence_Vtbl, 0x0a753dce",
        "id ID3D12Fence",
    ),
    (
        "another enumerator",
        D3D12,
        r"(D3D12_BARRIER_SYNC_COPY: D3D12_BARRIER_SYNC = D3D12_BARRIER_SYNC\()",
        r"\g<1>1 + ",
        "const D3D12_BARRIER_SYNC_COPY",
    ),
    ("another number", WINDOWS, r"WM_INPUT: u32 = 255;", "WM_INPUT: u32 = 254;", "const WM_INPUT"),
    (
        "a handle in 32 bits",
        FOUNDATION,
        r"INVALID_HANDLE_VALUE: HANDLE = HANDLE\(-1 as _\)",
        "INVALID_HANDLE_VALUE: HANDLE = HANDLE(0xFFFFFFFFu32 as _)",
        "const INVALID_HANDLE_VALUE",
    ),
    (
        "an enum of another width",
        DXGI,
        r"pub struct DXGI_GPU_PREFERENCE\(pub i32\)",
        "pub struct DXGI_GPU_PREFERENCE(pub i8)",
        "slot IDXGIFactory6.EnumAdapterByGpuPreference",
    ),
    (
        "two methods swapped",
        D3D12,
        r"(    pub Map: [^\n]*\n)(    pub Unmap: [^\n]*\n)",
        r"\2\1",
        "slot ID3D12Resource.Map",
    ),
    (
        "BOOL taken for HRESULT",
        FOUNDATION,
        r"(fn CloseHandle\(_: HANDLE\) -> windows_core::)BOOL",
        r"\1HRESULT",
        "function CloseHandle",
    ),
    (
        "HRESULT taken for BOOL",
        D3D12,
        r"(pub GetDeviceRemovedReason: [^\n]*-> windows_core::)HRESULT",
        r"\1BOOL",
        "slot ID3D12Device.GetDeviceRemovedReason",
    ),
    (
        "another library",
        "System/Threading.rs",
        r'"kernel32.dll" "system" fn WaitForSingleObject',
        '"user32.dll" "system" fn WaitForSingleObject',
        "library of WaitForSingleObject",
    ),
    (
        "another interface returned",
        DXGI,
        r"(pub unsafe fn CreateSwapChainForHwnd[^\n]*Result<)IDXGISwapChain1>",
        r"\1IDXGISwapChain4>",
        "call of IDXGIFactory2.CreateSwapChainForHwnd",
    ),
    (
        "another interface taken",
        D3D12,
        r"(pub unsafe fn SetPipelineState<P0>[^\n]*\n    where\n        P0: windows_core::Param<)ID3D12PipelineState>",
        r"\1ID3D12Fence>",
        "call of ID3D12GraphicsCommandList.SetPipelineState",
    ),
    (
        "source and target swapped",
        D3D12,
        r"pdstbuffer\.abi\(\), dstoffset, psrcbuffer\.abi\(\), srcoffset",
        "psrcbuffer.abi(), srcoffset, pdstbuffer.abi(), dstoffset",
        "call of ID3D12GraphicsCommandList.CopyBufferRegion",
    ),
    (
        "x and y swapped",
        WINDOWS,
        r"(SetWindowPos\(hwnd, hwndinsertafter\.unwrap_or_default\(\), )x, y,",
        r"\1y, x,",
        "call of .SetWindowPos",
    ),
    (
        "true for false",
        D3D12,
        r"(\(self\)\.SetEnableGPUBasedValidation\)\([^\n]*?)enable\.into\(\)",
        r"\1(!enable).into()",
        "SetEnableGPUBasedValidation",
    ),
    (
        "a slice without its length",
        INPUT,
        r"windows_core::count\(prawinputdevices\.len\(\)\)",
        "64",
        "call of .RegisterRawInputDevices",
    ),
    (
        "bytes counted as elements",
        D3D12,
        r"(pub unsafe fn Serialize\(&self, pdata: &mut \[)u8\]",
        r"\1u32]",
        "call of ID3D12PipelineLibrary.Serialize",
    ),
    (
        "a short array",
        D3D12,
        r"colorrgba: &\[f32; 4\]",
        "colorrgba: &[f32; 3]",
        "call of ID3D12GraphicsCommandList.ClearRenderTargetView",
    ),
    (
        "two ids swapped",
        D3D12,
        r"\bclsid, &T::IID,",
        "&T::IID, clsid,",
        "call of ID3D12DeviceFactory.GetConfigurationInterface",
    ),
    (
        "an output taken for an input",
        WINDOWS,
        r"(GetClientRect\((?:hwnd: |_: )[\w:]+, (?:lprect|_): \*)mut",
        r"\1const",
        "call of .GetClientRect",
    ),
]
# These the compiler refuses already.
CHAINS = [
    (
        "a wrong ancestor",
        r"(interface!\(IDXGIAdapter4, [^\n]*), IDXGIAdapter3\)",
        r"\1, IDXGIOutput, IDXGIAdapter3)",
    ),
    (
        "a wrong parent",
        r"(interface!\(IDXGIAdapter4, IDXGIAdapter4_Vtbl, \w+)[^\n]*;",
        r"\1, IDXGIObject);",
    ),
]


class PlantedFaults(unittest.TestCase):
    def setUp(self) -> None:
        folder = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        self.addCleanup(folder.cleanup)
        for name, value in (
            ("FORK", Path(folder.name, "fork")),
            ("WORK", Path(folder.name, "work")),
        ):
            self.addCleanup(setattr, headers, name, getattr(headers, name))
            setattr(headers, name, value)
        shutil.copytree(FORK, headers.FORK)

    def plant(self, file: str, pattern: str, fault: str) -> bool:
        path = headers.FORK / "src/Win32" / file
        text = path.read_text("utf-8")
        changed = re.sub(pattern, fault, text, flags=re.S)
        path.write_text(changed, "utf-8")
        return changed != text

    def test_each_fault_is_reported(self) -> None:
        planted = [(what, key) for what, file, *change, key in FAULTS if self.plant(file, *change)]
        # An item that no crate uses any more is not in the bindings, and its fault can't be planted.
        self.assertGreater(len(planted), len(FAULTS) // 2)
        with self.assertRaises(Unsupported) as raised:
            headers.compare()
        for what, key in planted:
            with self.subTest(what):
                self.assertIn(key, str(raised.exception))

    def test_the_compiler_refuses_wrong_ancestors(self) -> None:
        good = (headers.FORK / "src/Win32" / DXGI).read_text("utf-8")
        headers.WORK.mkdir()
        for what, *change in CHAINS:
            with self.subTest(what):
                self.assertTrue(self.plant(DXGI, *change))
                with self.assertRaisesRegex(Unsupported, "rustc.exe failed"):
                    headers.rust_facts(headers.declared())
                (headers.FORK / "src/Win32" / DXGI).write_text(good, "utf-8")


if __name__ == "__main__":
    unittest.main()
