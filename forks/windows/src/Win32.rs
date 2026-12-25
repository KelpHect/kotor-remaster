// Written by tools/windows/bindings.py. Don't edit.

pub mod Foundation;
pub mod Graphics {
    pub mod Direct3D;
    pub mod Direct3D12;
    pub mod Dxgi;
    pub mod Gdi;
}
pub mod Media {
    pub mod Audio;
    pub mod Multimedia;
}
pub mod Security;
pub mod Storage {
    pub mod FileSystem;
}
pub mod System {
    pub mod Com;
    pub mod Diagnostics {
        pub mod Debug;
    }
    pub mod IO;
    pub mod LibraryLoader;
    pub mod Memory;
    pub mod Performance;
    pub mod Pipes;
    pub mod ProcessStatus;
    pub mod Registry;
    pub mod Threading;
}
pub mod UI {
    pub mod Controls;
    pub mod HiDpi;
    pub mod Input;
    pub mod WindowsAndMessaging;
}
