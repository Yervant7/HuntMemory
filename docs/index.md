# HuntMemory (HMem) 🔍⚡

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](license.md)
[![Platform](https://img.shields.io/badge/Platform-Android%2010%2B%20(API%2029%2B)-green.svg)](https://developer.android.com)
[![Architecture](https://img.shields.io/badge/Architecture-ARM64%20Only-orange.svg)](https://developer.arm.com)
[![Rust](https://img.shields.io/badge/Rust-Edition%202024-black.svg?logo=rust)](https://www.rust-lang.org)
[![Kotlin](https://img.shields.io/badge/Kotlin-2.5-purple.svg?logo=kotlin)](https://kotlinlang.org)
[![Jetpack Compose](https://img.shields.io/badge/UI-Jetpack%20Compose-4285F4.svg?logo=jetpackcompose)](https://developer.android.com/jetpack/compose)

**HuntMemory (HMem)** is a high-performance process memory editor and scanner designed exclusively for **Android 10+ (API 29+)** on **ARM64 (`arm64-v8a` / `aarch64-linux-android`)**.

The project pairs a modern **Jetpack Compose** floating overlay UI with an ultra-fast **Rust 2024** scanning core accelerated by **ARM NEON SIMD**, interfacing directly with the Linux kernel via the **[HMKPM](https://github.com/Yervant7/HuntMemory-KPM) (KernelPatch Module)**.

---

## 🧭 Documentation Navigation

<div class="grid cards" markdown>

-   :material-layers-triple:{ .lg .middle } __[System Architecture](architecture.md)__

    ---

    Explore the multi-tier isolation model, Android `OverlayService`, `libsu` RootService AIDL IPC, and the Rust JNI engine.

    [:octicons-arrow-right-24: Read Architecture](architecture.md)

-   :material-flash-outline:{ .lg .middle } __[Memory Scanning Engine](memory-scanning.md)__

    ---

    Understand the ARM64 NEON SIMD vectorization, V2P resident-range coalescing, 4 MiB chunked scanning, XOR-keypair obscured types, and memory region filtering.

    [:octicons-arrow-right-24: Read Scanning Guide](memory-scanning.md)

-   :material-code-json:{ .lg .middle } __[Lua Scripting & Canvas](lua-scripting.md)__

    ---

    Automate scans with Lua 5.4, use the native `hmem.*` API, create dynamic menus, and render hardware-accelerated 2D Canvas telemetry overlays.

    [:octicons-arrow-right-24: Read Scripting Guide](lua-scripting.md)

-   :material-shield-key-outline:{ .lg .middle } __[HMKPM Kernel Protocol](kernel-protocol.md)__

    ---

    Deep-dive into the `SYS_GETRESUID` kernel interface (148), C-ABI struct layouts, batch buffer memory alignments, and MMU `pgd` resolution.

    [:octicons-arrow-right-24: Read Protocol Spec](kernel-protocol.md)

-   :material-hammer-wrench:{ .lg .middle } __[Building & Setup](building.md)__

    ---

    Prerequisites, Android NDK 30+ setup, Rust 2024 `cargo-ndk` compilation, Gradle automation, and troubleshooting.

    [:octicons-arrow-right-24: Read Build Guide](building.md)

</div>

---

## 📱 Target Device Requirements

To run HuntMemory on your device:

1. **Architecture**: Physical 64-bit ARM device (`arm64-v8a` / `aarch64`).
2. **Android Version**: Android 10.0+ (API level 29 or higher).
3. **Kernel Version**: Kernel Linux 4.14+.
4. **Root Environment**: Magisk 26+, KernelSU, or APatch with root granted.
5. **KernelPatch & HuntMemory-KPM (HMKPM)**:
    - Device kernel patched with **[KernelPatch](https://github.com/bmax121/KernelPatch)** or **[KPM-Manager](https://github.com/Yervant7/KPM-Manager)**.
    - **[HMKPM](https://github.com/Yervant7/HuntMemory-KPM)** loaded to enable direct MMU memory access via the `SYS_GETRESUID` kernel interface.
6. **Overlay Permission**:
    - Grant **"Display over other apps"** (`SYSTEM_ALERT_WINDOW`) when prompted on the initial launch.

---

## 🏛️ System Architecture Preview

HuntMemory isolates presentation, privileged operations, and native computation across distinct security domains:

```mermaid
graph TD
    subgraph UI_Space ["Android App (Userspace - App Process)"]
        UI["Overlay UI (Jetpack Compose)"]
        VK["Virtual Keyboard (QWERTY / NUM / HEX)"]
        Canvas_UI["LuaCanvasOverlay (GPU / DrawScope)"]
        Tabs["Tabs (Process / Scan / Table / Lua / Settings)"]
        Conn["HMemServiceConnection (IPC Client)"]
    end

    subgraph Root_Space ["Root Service (Userspace - UID 0 via libsu)"]
        RS["HMemService (RootService AIDL + UID Auth)"]
        NB["NativeBridge (JNI @FastNative)"]
        subgraph Rust_Engine ["Rust Engine (libhmem_jni.so)"]
            SCAN["Scanner (ARM NEON SIMD + Kernel)"]
            EDIT["Editor & FreezeEngine (Worker Thread)"]
            SCRIPT["Lua 5.4 Engine (mlua + hmem.* API)"]
            MAPS["VMA / Maps Parser & V2P Inspector"]
            KPMC["HMKPM Client (v3.3.0 Kernel Interface)"]
        end
    end

    subgraph Kernel_Space ["Kernel Space (KernelPatch Module)"]
        KPM["HMKPM (KernelPatch Module)"]
        PGD["MMU Page Table Walking (task->mm->pgd)"]
        MEM["Target Process Physical RAM"]
    end

    UI --> Conn
    VK --> UI
    Tabs --> UI
    Conn -- "AIDL / Binder IPC" --> RS
    RS --> NB
    NB --> Rust_Engine
    SCRIPT -. "Canvas & UI Callbacks" .-> Canvas_UI
    KPMC -- "Syscall getresuid (Magic 0x00484D4B504D)" --> KPM
    KPM --> PGD
    PGD --> MEM
```

---

## ✨ Key Features

- 🎯 **SIMD-Accelerated & In-Kernel Memory Scanning**:
    - **ARM NEON Intrinsics**: Vectorized memory evaluation processing up to 16 bytes per cycle.
    - **In-Kernel MMU Scan & Opt-In Flags**: Switch between `Rust NEON SIMD`, `Kernel Direct (HMKPM)`, and `Auto`, with opt-in `LOW_CONTENTION` locking and `PTE_AF` `SKIP_UNACCESSED` filtering on HMKPM v3.3.0.
    - **Multi-Type & Auto Scan**: Search across multiple integer and floating-point types (`Byte`, `Short`, `Int`, `Long`, `Float`, `Double`, `Float16`) simultaneously.
    - **Array of Bytes (AoB) Signature Scan**: Discover complex byte sequences with wildcard masks (`?`, `??`, `*`).
    - **Range & Group Scanning**: Locate values within bounds or discover structured variables grouped closely in memory (`spec:distance`).
    - **Unknown & Differential Scans**: Track dynamic values with *Increased*, *Decreased*, *Changed*, *Unchanged*, and delta filters.
    - **Session Checkpoints, Undo & Multi-Tab Workflows**: Save checkpoints, undo refinements, clone/copy matches across search tabs, and paginate over compact binary IPC buffers.

- 📜 **Lua 5.4 Scripting & Canvas Overlay**:
    - **Native `hmem.*` & `canvas.*` API**: Sandboxed Lua 5.4 scripting for automated memory scans, batch editing, and pointer traversal.
    - **Dynamic Overlay Menus & Event Loop**: Create custom floating control menus, prompts, and responsive button/toggle handlers directly in Lua.
    - **On-Screen 2D Canvas Overlay**: Hardware-accelerated 2D lines, bounding boxes, circles, and text rendering overlaying foreground applications.

- 🔐 **Obscured & Scientific Number Support**:
    - **XOR-Keypair Decoding**: Native scanning and editing for XOR-encoded obscured types (`ObscuredInt`, `ObscuredFloat`, `ObscuredDouble`, `ObscuredLong`).
    - **BigDouble / Scientific Structs**: Parse and modify scientific mantissa/exponent structures used by incremental engines (`BreakInfinity` / `Decimal`).

- 🗺️ **Comprehensive Memory Region Filtering & HMKPM v3.3.0 Controls**:
    - Prefers Layer 2 BTF-gated kernel VMA enumeration (`HMKPM_MAGIC_ENUM_VMAS`), falling back to the streaming `/proc/<pid>/maps` parser and Layer 1 hardware page-table enumeration (`HMKPM_MAGIC_ENUM_REGIONS`).
    - Automatically classifies memory mappings: `Anonymous [A]`, `C++ Alloc [CA]`, `C++ BSS [CB]`, `C++ Data [CD]`, `C++ Heap [CH]`, `Java Heap [JH]`, `Stack [S]`, `Ashmem [AS]`, `Native Libraries [NL]`, and `Files [F]`.
    - Zero-FD V2P page residency verification (`HMKPM_MAGIC_V2P_BATCH`), hugepage coalescing, Lockless read-only mode handling, bundled `.kpm` export, and runtime `/proc` `fsnotify` mode/caller-UID controls (lazy attach-once).

- ✏️ **Real-Time Memory Editing & Freeze Engine**:
    - Single and batch memory writing with physical RAM page validation.
    - Low-overhead native background thread maintaining locked values at configurable intervals (default: 100ms).

- 📱 **Modern Floating Overlay UI**:
    - Fully resizable and movable overlay built with Jetpack Compose Material 3.
    - **Integrated Contextual Virtual Keyboard**: Custom QWERTY, Numeric, and Hexadecimal input without triggering system IME displacements.

---

## 🛠️ Quick Build

```bash
# Clone repository
git clone https://github.com/Yervant7/HuntMemory.git
cd HuntMemory

# Add ARM64 Rust target & cargo-ndk
rustup target add aarch64-linux-android
cargo install cargo-ndk

# Compile Debug APK (Rust native library compiles automatically)
.\gradlew assembleDebug
```

For complete compilation guidelines, refer to the [Building Guide](building.md).
