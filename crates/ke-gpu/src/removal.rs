//! What can be learned about a device that was removed.
//!
//! Direct3D notes which commands the GPU has finished and which memory comes and goes, and hands the notes out when the
//! GPU itself has failed. Its name for them is DRED: device removed extended data.

use std::fmt;
use std::path::PathBuf;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DRIVER_INTERNAL_ERROR,
    DXGI_ERROR_INVALID_CALL,
};
use windows::core::{Interface, PCWSTR};

use crate::{Device, dump};

/// Commands shown around the one that the GPU was working on.
const AROUND: usize = 5;

/// Names of the commands that open and close a debug marker.
const BEGIN: &str = "begin";
const END: &str = "end";

/// Why a device was removed, as far as Windows, Direct3D and the driver tell.
///
/// Its text form has several lines and is meant for a report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    /// The driver's reason.
    pub reason: String,
    /// Command lists that the GPU had not finished. Empty when the GPU isn't at fault.
    pub unfinished: Vec<UnfinishedList>,
    /// Where the GPU used memory that wasn't there, if it did.
    pub fault: Option<PageFault>,
    /// The DirectX dump file, for PIX.
    pub dump: Option<PathBuf>,
}

/// A command list that the GPU had not finished.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnfinishedList {
    /// Name of its queue.
    pub queue: String,
    /// Its own name.
    pub list: String,
    /// How many of its commands are done. The next one is the likely culprit.
    pub done: usize,
    /// Its commands.
    pub commands: Vec<Command>,
}

/// One command of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// What it does.
    pub name: &'static str,
    /// The text of the debug marker that it sets.
    pub marker: Option<String>,
}

/// A use of memory that wasn't there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageFault {
    /// The GPU's address of it.
    pub address: u64,
    /// Objects that lie there.
    pub present: Vec<String>,
    /// Objects that lay there and were freed shortly before.
    pub freed: Vec<String>,
}

impl Device {
    /// Why the device was removed. `None` while it works.
    ///
    /// May take some seconds, because it waits for the dump file.
    pub fn removal(&self) -> Option<Removal> {
        // SAFETY: a query without arguments.
        let error = unsafe { self.0.raw.GetDeviceRemovedReason() }.err()?;
        let name = match error.code() {
            DXGI_ERROR_DEVICE_HUNG => "DXGI_ERROR_DEVICE_HUNG",
            DXGI_ERROR_DEVICE_REMOVED => "DXGI_ERROR_DEVICE_REMOVED",
            DXGI_ERROR_DEVICE_RESET => "DXGI_ERROR_DEVICE_RESET",
            DXGI_ERROR_DRIVER_INTERNAL_ERROR => "DXGI_ERROR_DRIVER_INTERNAL_ERROR",
            DXGI_ERROR_INVALID_CALL => "DXGI_ERROR_INVALID_CALL",
            _ => "unknown error",
        };
        let mut removal = Removal {
            reason: format!("{name}: {error}"),
            unfinished: Vec::new(),
            fault: None,
            dump: dump::collect(&self.0.raw),
        };
        if let Ok(notes) = self.0.raw.cast::<ID3D12DeviceRemovedExtendedData2>() {
            // SAFETY: the lists that both calls return belong to the device and live as long as it does.
            unsafe {
                if let Ok(output) = notes.GetAutoBreadcrumbsOutput1() {
                    removal.unfinished = unfinished_lists(output.pHeadAutoBreadcrumbNode);
                }
                let mut output = D3D12_DRED_PAGE_FAULT_OUTPUT2::default();
                if notes.GetPageFaultAllocationOutput2(&mut output).is_ok() {
                    removal.fault = page_fault(&output);
                }
            }
        }
        Some(removal)
    }

    /// Makes the device fail as if the driver had given it up, to see what the program does then.
    pub fn force_removal(&self) {
        // SAFETY: a call without arguments.
        unsafe { self.0.raw.RemoveDevice() };
    }
}

/// Reads Direct3D's notes about command lists.
///
/// # Safety
///
/// `node` is null or starts a valid chain.
unsafe fn unfinished_lists(mut node: *const D3D12_AUTO_BREADCRUMB_NODE1) -> Vec<UnfinishedList> {
    let mut lists = Vec::new();
    // SAFETY: the caller vouches for the chain. Each count belongs to the array beside it.
    unsafe {
        while let Some(list) = node.as_ref() {
            let done = list.pLastBreadcrumbValue.as_ref().map_or(0, |done| *done as usize);
            let mut commands: Vec<Command> = slice(list.pCommandHistory, list.BreadcrumbCount)
                .iter()
                .map(|command| Command { name: command_name(*command), marker: None })
                .collect();
            for context in slice(list.pBreadcrumbContexts, list.BreadcrumbContextsCount) {
                if let Some(command) = commands.get_mut(context.BreadcrumbIndex as usize) {
                    command.marker = Some(text(context.pContextString));
                }
            }
            if done < commands.len() {
                let (queue, name) = (text(list.pCommandQueueDebugNameW), text(list.pCommandListDebugNameW));
                lists.push(UnfinishedList { queue, list: name, done, commands });
            }
            node = list.pNext;
        }
    }
    lists
}

/// Reads Direct3D's notes about memory. `None` when no wrong address was used.
///
/// # Safety
///
/// Both chains in `output` are null or valid.
unsafe fn page_fault(output: &D3D12_DRED_PAGE_FAULT_OUTPUT2) -> Option<PageFault> {
    if output.PageFaultVA == 0 {
        return None;
    }
    let names = |mut node: *const D3D12_DRED_ALLOCATION_NODE1| {
        let mut names = Vec::new();
        // SAFETY: the caller vouches for the chain.
        while let Some(object) = unsafe { node.as_ref() } {
            let kind = match object.AllocationType {
                D3D12_DRED_ALLOCATION_TYPE_RESOURCE => "resource",
                D3D12_DRED_ALLOCATION_TYPE_HEAP => "heap",
                D3D12_DRED_ALLOCATION_TYPE_DESCRIPTOR_HEAP => "descriptor heap",
                D3D12_DRED_ALLOCATION_TYPE_COMMAND_ALLOCATOR => "command allocator",
                _ => "object",
            };
            // SAFETY: as above.
            names.push(format!("{kind} \"{}\"", unsafe { text(object.ObjectNameW) }));
            node = object.pNext;
        }
        names
    };
    Some(PageFault {
        address: output.PageFaultVA,
        present: names(output.pHeadExistingAllocationNode),
        freed: names(output.pHeadRecentFreedAllocationNode),
    })
}

/// # Safety
///
/// `start` is null or points at `count` valid values.
unsafe fn slice<'a, T>(start: *const T, count: u32) -> &'a [T] {
    // SAFETY: the caller vouches for a pointer that isn't null.
    if start.is_null() { &[] } else { unsafe { std::slice::from_raw_parts(start, count as usize) } }
}

/// # Safety
///
/// `text` is null or a terminated string.
unsafe fn text(text: PCWSTR) -> String {
    // SAFETY: the caller vouches for a pointer that isn't null.
    if text.is_null() { "unnamed".into() } else { String::from_utf16_lossy(unsafe { text.as_wide() }) }
}

fn command_name(command: D3D12_AUTO_BREADCRUMB_OP) -> &'static str {
    match command {
        D3D12_AUTO_BREADCRUMB_OP_SETMARKER => "marker",
        D3D12_AUTO_BREADCRUMB_OP_BEGINEVENT => BEGIN,
        D3D12_AUTO_BREADCRUMB_OP_ENDEVENT => END,
        D3D12_AUTO_BREADCRUMB_OP_DRAWINSTANCED | D3D12_AUTO_BREADCRUMB_OP_DRAWINDEXEDINSTANCED => "draw",
        D3D12_AUTO_BREADCRUMB_OP_DISPATCHMESH => "dispatch mesh",
        D3D12_AUTO_BREADCRUMB_OP_DISPATCH => "dispatch",
        D3D12_AUTO_BREADCRUMB_OP_EXECUTEINDIRECT => "indirect draw or dispatch",
        D3D12_AUTO_BREADCRUMB_OP_COPYBUFFERREGION => "copy buffer",
        D3D12_AUTO_BREADCRUMB_OP_COPYTEXTUREREGION => "copy texture",
        D3D12_AUTO_BREADCRUMB_OP_COPYRESOURCE => "copy resource",
        D3D12_AUTO_BREADCRUMB_OP_COPYTILES => "copy tiles",
        D3D12_AUTO_BREADCRUMB_OP_RESOLVEQUERYDATA => "resolve queries",
        D3D12_AUTO_BREADCRUMB_OP_CLEARRENDERTARGETVIEW => "clear colour",
        D3D12_AUTO_BREADCRUMB_OP_CLEARDEPTHSTENCILVIEW => "clear depth",
        D3D12_AUTO_BREADCRUMB_OP_CLEARUNORDEREDACCESSVIEW => "clear storage",
        D3D12_AUTO_BREADCRUMB_OP_RESOURCEBARRIER | D3D12_AUTO_BREADCRUMB_OP_BARRIER => "barrier",
        D3D12_AUTO_BREADCRUMB_OP_WRITEBUFFERIMMEDIATE => "write value",
        D3D12_AUTO_BREADCRUMB_OP_PRESENT => "present",
        D3D12_AUTO_BREADCRUMB_OP_BEGINSUBMISSION => "begin submission",
        D3D12_AUTO_BREADCRUMB_OP_ENDSUBMISSION => "end submission",
        D3D12_AUTO_BREADCRUMB_OP_BEGIN_COMMAND_LIST => "begin list",
        _ => "other command",
    }
}

impl fmt::Display for Removal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "reason: {}", self.reason)?;
        if self.unfinished.is_empty() {
            writeln!(f, "last GPU work: no record, so the GPU itself has probably not failed")?;
        }
        for list in &self.unfinished {
            write!(f, "{list}")?;
        }
        if let Some(fault) = &self.fault {
            write!(f, "{fault}")?;
        }
        if let Some(dump) = &self.dump {
            writeln!(f, "dump file for PIX: {}", dump.display())?;
        }
        Ok(())
    }
}

impl UnfinishedList {
    /// Texts of the debug markers around the command that was next, the outermost first.
    pub fn markers(&self) -> Vec<&str> {
        let mut open = Vec::new();
        for command in self.commands.iter().take(self.done + 1) {
            match command.name {
                BEGIN => open.push(command.marker.as_deref().unwrap_or("unnamed")),
                END => {
                    open.pop();
                }
                _ => {}
            }
        }
        open
    }
}

impl fmt::Display for UnfinishedList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self { queue, list, done, commands } = self;
        writeln!(f, "unfinished work: \"{list}\" on \"{queue}\", {done} of {} commands done", commands.len())?;
        let markers = self.markers();
        if !markers.is_empty() {
            writeln!(f, "  in {}", markers.join(" > "))?;
        }
        let shown = done.saturating_sub(AROUND)..commands.len().min(done + AROUND + 1);
        for index in shown {
            let Command { name, marker } = &commands[index];
            let arrow = if index == *done { "->" } else { "  " };
            write!(f, "  {arrow} {index:4} {name}")?;
            match marker {
                Some(marker) => writeln!(f, " \"{marker}\"")?,
                None => writeln!(f)?,
            }
        }
        Ok(())
    }
}

impl fmt::Display for PageFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "page fault: the GPU used address {:#x}, where nothing is", self.address)?;
        for (what, names) in [("nearby", &self.present), ("freed shortly before", &self.freed)] {
            if !names.is_empty() {
                writeln!(f, "  {what}: {}", names.join(", "))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use windows::core::w;

    use super::*;
    use crate::{AdapterChoice, DeviceDesc};

    /// Direct3D only takes notes when it was told to before the device was opened.
    #[test]
    fn devices_take_notes() {
        let sdk = PathBuf::from(env!("KE_DIRECTX_SDK"));
        let software = sdk.join("microsoft.direct3d.warp/build/native/bin/x64/d3d10warp.dll");
        let device = Device::new(&DeviceDesc {
            adapter: AdapterChoice::Software(Some(software)),
            agility: Some(sdk.join("microsoft.direct3d.d3d12/build/native/bin/x64")),
            ..Default::default()
        })
        .expect("the software adapter meets the requirements");
        let device: ID3D12DeviceConfiguration = device.0.raw.cast().expect("a runtime of our own");
        // SAFETY: a query without arguments.
        let flags = unsafe { device.GetDesc() }.Flags;
        for wanted in [
            D3D12_DEVICE_FLAG_DRED_AUTO_BREADCRUMBS_ENABLED,
            D3D12_DEVICE_FLAG_DRED_BREADCRUMB_CONTEXT_ENABLED,
            D3D12_DEVICE_FLAG_DRED_PAGE_FAULT_REPORTING_ENABLED,
        ] {
            assert_eq!(flags & wanted, wanted, "{flags:?}");
        }
    }

    /// The notes of a GPU that hung in the third of four commands of its second list.
    #[test]
    fn the_command_that_hung_is_marked() {
        let commands = [
            D3D12_AUTO_BREADCRUMB_OP_BEGINEVENT,
            D3D12_AUTO_BREADCRUMB_OP_BARRIER,
            D3D12_AUTO_BREADCRUMB_OP_DISPATCHMESH,
            D3D12_AUTO_BREADCRUMB_OP_ENDEVENT,
        ];
        let mut contexts = [D3D12_DRED_BREADCRUMB_CONTEXT { BreadcrumbIndex: 0, pContextString: w!("opaque") }];
        let (all, two) = (4_u32, 2_u32);
        let node = |list, done: &u32, next: *const D3D12_AUTO_BREADCRUMB_NODE1| D3D12_AUTO_BREADCRUMB_NODE1 {
            pCommandListDebugNameW: list,
            pCommandQueueDebugNameW: w!("direct"),
            BreadcrumbCount: 4,
            pLastBreadcrumbValue: done,
            pCommandHistory: commands.as_ptr(),
            pNext: next,
            ..Default::default()
        };
        let mut hung = node(w!("scene"), &two, std::ptr::null());
        hung.BreadcrumbContextsCount = 1;
        hung.pBreadcrumbContexts = contexts.as_mut_ptr();
        let finished = node(w!("shadows"), &all, &hung);

        // SAFETY: the chain, its arrays and its strings live until the end of the test.
        let lists = unsafe { unfinished_lists(&finished) };
        assert_eq!(lists.len(), 1, "a finished list is no news: {lists:?}");
        let expected = r#"unfinished work: "scene" on "direct", 2 of 4 commands done
  in opaque
        0 begin "opaque"
        1 barrier
  ->    2 dispatch mesh
        3 end
"#;
        assert_eq!(lists[0].to_string(), expected);
    }

    #[test]
    fn a_page_fault_names_what_lay_there() {
        let freed = D3D12_DRED_ALLOCATION_NODE1 {
            ObjectNameW: w!("old shadow map"),
            AllocationType: D3D12_DRED_ALLOCATION_TYPE_RESOURCE,
            ..Default::default()
        };
        let heap =
            D3D12_DRED_ALLOCATION_NODE1 { AllocationType: D3D12_DRED_ALLOCATION_TYPE_HEAP, ..Default::default() };
        let mut output = D3D12_DRED_PAGE_FAULT_OUTPUT2 {
            PageFaultVA: 0x1_2340_0000,
            pHeadExistingAllocationNode: &heap,
            pHeadRecentFreedAllocationNode: &freed,
            ..Default::default()
        };
        // SAFETY: both chains live until the end of the test.
        let fault = unsafe { page_fault(&output) }.expect("an address was given");
        let expected = r#"page fault: the GPU used address 0x123400000, where nothing is
  nearby: heap "unnamed"
  freed shortly before: resource "old shadow map"
"#;
        assert_eq!(fault.to_string(), expected);
        output.PageFaultVA = 0;
        // SAFETY: as above.
        assert_eq!(unsafe { page_fault(&output) }, None, "0 means that there was no page fault");
    }
}
