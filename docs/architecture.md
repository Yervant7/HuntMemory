# HuntMemory System Architecture

HuntMemory (HMem) is engineered as a multi-tier, high-performance process memory editor and scanner for **Android 10+ (API 29+)** running exclusively on **ARM64 (`arm64-v8a` / `aarch64-linux-android`)**.

---

## 🏛️ High-Level Overview

The system isolates execution across four privilege and execution domains:

```mermaid
graph TD
    subgraph App_Domain ["Application Process (Userspace - App UID)"]
        UI["Overlay UI (Jetpack Compose)"]
        VK["Integrated Virtual Keyboard (QWERTY / NUM / HEX)"]
        Canvas_UI["LuaCanvasOverlay (GPU / DrawScope)"]
        VM["UI ViewModels & StateFlows"]
        Bridge["LuaUiBridge (Dynamic UI / Canvas Dispatcher)"]
        IPC_Client["HMemServiceConnection (Binder Client)"]
    end

    subgraph Root_Domain ["Root Service Process (Userspace - UID 0 via libsu)"]
        RS["HMemService (RootService AIDL + UID Auth)"]
        NB["NativeBridge (JNI @FastNative)"]
        subgraph Rust_Engine ["Rust Engine (libhmem_jni.so)"]
            SCAN["Scanner (ARM NEON SIMD + Kernel)"]
            EDIT["Memory Editor & FreezeEngine"]
            SCRIPT["Lua 5.4 Engine (mlua + hmem.* API)"]
            MAPS["VMA / Maps Parser & V2P Inspector"]
            KPMC["HMKPM Client (v3.3.0 Kernel Interface)"]
        end
    end

    subgraph Kernel_Domain ["Kernel Space (KernelPatch Environment)"]
        KPM["HMKPM (KernelPatch Module)"]
        PGD["MMU Page Table Resolver (task->mm->pgd)"]
        PHYS_MEM["Physical Target Process RAM"]
    end

    UI --> VM
    VK --> UI
    VM --> IPC_Client
    IPC_Client -- "AIDL / Binder IPC" --> RS
    RS --> NB
    NB --> Rust_Engine
    SCRIPT -. "Canvas & UI Callbacks" .-> Bridge
    Bridge --> Canvas_UI
    Bridge --> UI
    KPMC -- "Syscall getresuid (Magic: 0x00484D4B504D)" --> KPM
    KPM --> PGD
    PGD --> PHYS_MEM
```

---

## 📱 1. Presentation Layer (App Process)

The user-facing presentation layer runs in a standard Android app process and is built entirely using **Jetpack Compose**.

### Key Components

- **`OverlayService` & `MemoryScanRunner`**:
  - Implements an Android `LifecycleService` providing lifecycle support (`SavedStateRegistryOwner`, `ViewModelStoreOwner`, `foregroundServiceType="specialUse"`) to Compose floating windows.
  - Scopes `MemoryScanRunner` and lifecycle-aware `StateFlow` collection (`collectAsStateWithLifecycle`) to the overlay service lifecycle, pausing background process polling when the Processes tab is hidden.
  - Attaches views to the system `WindowManager` using `WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY`.
  - Supports dynamic resizing, repositioning, and collapse into a floating bubble overlay.

- **`KpmAssetExporter` & `FsnotifyAppPickerDialog`**:
  - `KpmAssetExporter` exports the pinned bundled `hmkpm.kpm` asset (fetched at build time by `downloadHmkpm`) to internal storage for installation in KernelPatch, APatch, or KPM-Manager.
  - `FsnotifyAppPickerDialog` lets users select up to 16 caller UIDs for the runtime `/proc` `fsnotify` allowlist.

- **`LuaCanvasOverlay` & `LuaUiBridge`**:
  - Hardware-accelerated transparent overlay window rendering 2D geometry, text, bounding boxes, and telemetry overlays over applications using Compose `DrawScope`.
  - Dispatches interactive UI events (toasts, alerts, prompt inputs, dynamic menus) triggered by running Lua scripts.

- **Integrated Virtual Keyboard (`VirtualKeyboard`)**:
  - Eliminates reliance on the system Input Method Editor (IME), preventing window re-layouts or overlay displacements over foreground applications.
  - Dynamically renders contextual keyboard layouts: **QWERTY**, **Numeric / Decimal**, and **Hexadecimal**.

- **Asynchronous State Management**:
  - UI state is managed through `StateFlow` and Kotlin Coroutines on `Dispatchers.IO` / `Dispatchers.Default`, ensuring the main UI thread never blocks during intensive scanning or IPC calls.

---

## ⚡ 2. Privileged IPC Layer (Root Process)

To operate with root privileges and access low-level OS interfaces (`/proc/<pid>/maps` and HMKPM `SYS_GETRESUID` kernel syscalls), HuntMemory spawns a dedicated root daemon.

### Key Components

- **`libsu` RootService**:
  - Utilizes `com.github.topjohnwu.libsu` (`6.0.0`) to spawn an isolated root daemon executing with `UID 0`.
  - Communicates with the application process across process boundaries using standard Android Binder and AIDL (`IHMemService.aidl` and reverse `ILuaUiCallback.aidl`).

- **`HMemService`**:
  - Implements the server-side AIDL interface with caller UID authorization and validation of trusted native library and dump directories.
  - Loads the compiled native binary (`libhmem_jni.so`) in the root context.
  - Exposes compact binary IPC endpoints (`nativeScan*Fast`, `nativeFilter*Fast`, `nativeGetMemoryMapsBinary`, `nativeGetResultsPage`, `nativeBatchWriteBinary`, `nativeBatchReadWithFreezeBinary`), zero-FD process liveness checks (`nativeIsProcessAlive` via `kill(pid, 0)`), session checkpoint/clone/undo calls, runtime `/proc` `fsnotify` controls, and opt-in kernel scan flag configuration (`nativeSetKernelScanFlags`/`nativeGetKernelScanFlags`).

---

## 🦀 3. Native Engine Layer (Rust 2024 / JNI)

The computational engine is implemented in **Rust (Edition 2024)** and compiled into `libhmem_jni.so`.

### Key Components

- **Zero-Panic JNI Boundary**:
  - Every exported JNI function wraps execution inside `std::panic::catch_unwind`.
  - Errors are safely converted into typed error codes or structured JSON responses, preventing JVM/ART crashes.

- **`@FastNative` Optimization**:
  - Native functions avoid full JNI transition overhead when executing lightweight memory operations.

- **Lua 5.4 Scripting Engine (`script.rs`)**:
  - Embeds Lua 5.4 through `mlua`, exposing high-level memory automation, pointer traversal, batch edits, and 2D Canvas telemetry rendering via `hmem.*` and `canvas.*`.
  - Implements the `ScriptUiCallback` trait to bridge script execution with Android Compose UI components asynchronously.

- **Memory Map Streaming Parser (`maps.rs`) & Direct MMU V2P Resolver (`v2p.rs`)**:
  - Prefers Layer 2 BTF-gated kernel VMA enumeration (`HMKPM_MAGIC_ENUM_VMAS`) for zero-FD region and module-base resolution, falling back to streaming `/proc/[pid]/maps` parsing and Layer 1 hardware page-table region enumeration (`HMKPM_MAGIC_ENUM_REGIONS`).
  - Automatically merges contiguous adjacent regions sharing identical permissions, paths, and continuous file offsets into consolidated entries with `merged_count`.
  - **Zero-FD Kernel V2P Inspector (`v2p.rs`)**: Performs direct MMU page-table walks via HMKPM (`HMKPM_MAGIC_V2P_BATCH`), inspecting hardware `PAGE_FLAG_PRESENT` in 4096-entry batches with zero procfs page-map file descriptors.

- **Freeze Engine & Memory Editor (`editor.rs`)**:
  - Runs a dedicated background worker thread synchronized via `Arc<(Mutex<FreezeState>, Condvar)>`, partitioning locked addresses by `(pid, address)` for multi-process safety.
  - Validates physical page residency (`PAGE_FLAG_PRESENT`) on all memory write operations (`write_raw_bytes`) before dispatching kernel operations.
  - Re-applies desired memory values to registered addresses at configurable intervals (default: 100ms) with microsecond precision.

---

## 🛡️ 4. KernelPatch Module Layer (HMKPM)

HuntMemory interacts directly with physical memory through **HMKPM**, a specialized **KernelPatch Module**.

### Key Characteristics

- **Dedicated Kernel Interface**:
  - Dispatches via the `SYS_GETRESUID` syscall (Syscall ID 148 on aarch64) using a proprietary 64-bit magic constant (`0x0048_4D4B_504D`).

- **Direct MMU Translation (`pgd`)**:
  - Traverses the target process page tables directly (`task->mm->pgd`).
  - Resolves virtual-to-physical memory mappings.

- **Aligned Transfer Buffers, HMKPM v3.3.0 & Lockless Read-Only Mode**:
  - Small single transfers ($\le 256$ bytes) use an 8-byte aligned `AlignedStackBuf`, while large reads, writes, and scan loops use reusable 8-byte aligned heap buffers (`AlignedHeapBuf` / `KpmReadBuffer`).
  - Supports opt-in `PTE_AF` (`HMKPM_PAGE_FLAG_ACCESSED`, `HMKPM_FEATURE_AF_FILTER`, `HMKPM_FEATURE_IO_FLAGS`) filtering, `HMKPM_SCAN_FLAG_LOW_CONTENTION` locking, Layer 2 BTF-gated VMA enumeration (`HMKPM_MAGIC_ENUM_VMAS`), and lazy attach-once `/proc` `fsnotify` runtime control (`HMKPM_MAGIC_FSNOTIFY_CTL`).
  - When `mm_struct->mmap_lock` is unavailable on a kernel, HMKPM activates Lockless read-only mode (`is_lockless = 1`, `HMKPM_FEATURE_LOCKLESS`), preserving read, scan, V2P, and enumeration operations while returning `-EOPNOTSUPP` on writes.
