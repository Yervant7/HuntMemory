# HuntMemory (HMem) 🔍⚡

[![Documentation](https://img.shields.io/badge/Docs-GitHub%20Pages-526cfe.svg?logo=materialformkdocs&logoColor=white)](https://yervant7.github.io/HuntMemory/)
[![CI Build](https://github.com/Yervant7/HuntMemory/actions/workflows/ci.yml/badge.svg)](https://github.com/Yervant7/HuntMemory/actions/workflows/ci.yml)
[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/Platform-Android%2010%2B%20(API%2029%2B)-green.svg)](https://developer.android.com)
[![Architecture](https://img.shields.io/badge/Architecture-ARM64%20Only-orange.svg)](https://developer.arm.com)
[![Rust](https://img.shields.io/badge/Rust-Edition%202024-black.svg?logo=rust)](https://www.rust-lang.org)
[![Kotlin](https://img.shields.io/badge/Kotlin-2.5-purple.svg?logo=kotlin)](https://kotlinlang.org)
[![Jetpack Compose](https://img.shields.io/badge/UI-Jetpack%20Compose-4285F4.svg?logo=jetpackcompose)](https://developer.android.com/jetpack/compose)

**HuntMemory (HMem)** is a high-performance process memory editor and scanner designed exclusively for **Android 10+ (API 29+)** on **ARM64 (`arm64-v8a` / `aarch64-linux-android`)**.

The project pairs a modern **Jetpack Compose** floating overlay UI with an ultra-fast **Rust 2024** scanning core accelerated by **ARM NEON SIMD**, interfacing directly with the Linux kernel via the **[HMKPM](https://github.com/Yervant7/HuntMemory-KPM) (KernelPatch Module)**.

---

## 📱 Target Device Requirements

To run HuntMemory on your device:

1. **Architecture**: Physical 64-bit ARM device (`arm64-v8a` / `aarch64`).
2. **Android Version**: Android 10.0+ (API level 29 or higher).
3. **Kernel Version**: Kernel Linux (4.14+).
4. **Root Environment**:
  - Magisk 26+, KernelSU, or APatch with root granted.
5. **KernelPatch & HuntMemory-KPM(HMKPM)**:
  - Device kernel patched with **[KernelPatch](https://github.com/bmax121/KernelPatch)**.
  - Or Device kernel patched with **[KPM-Manager](https://github.com/Yervant7/KPM-Manager)**.
  - **[HMKPM](https://github.com/Yervant7/HuntMemory-KPM)** loaded to enable direct MMU memory access via the `SYS_GETRESUID` kernel interface.
6. **Overlay Permission**:
  - Grant **"Display over other apps"** (`SYSTEM_ALERT_WINDOW`) when prompted on the initial launch.


---

## 🏛️ System Architecture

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

For complete technical specifications, see the [System Architecture Documentation](docs/architecture.md).

---

## ✨ Key Features

- 🎯 **SIMD-Accelerated & In-Kernel Memory Scanning**:
  - **ARM NEON Intrinsics**: Vectorized memory evaluation processing up to 16 bytes per cycle.
  - **In-Kernel MMU Scan & Opt-In Flags**: Select between `Rust NEON SIMD`, `Kernel Direct (HMKPM)`, or `Auto`, with opt-in `LOW_CONTENTION` locking and `PTE_AF` `SKIP_UNACCESSED` filtering on HMKPM v3.3.0.
  - **Multi-Type & Auto Scan**: Search across multiple integer and floating-point types (`Byte`, `Short`, `Int`, `Long`, `Float`, `Double`, `Float16`) simultaneously.
  - **Array of Bytes (AoB) Signature Scan**: Discover complex byte sequences with wildcard masks (`?`, `??`, `*`).
  - **Range & Group Scanning**: Locate values within bounds or discover structured variables grouped closely in memory (`spec:distance`).
  - **Unknown & Differential Scans**: Track dynamic values with *Increased*, *Decreased*, *Changed*, *Unchanged*, and delta filters.
  - **Session Checkpoints, Undo & Multi-Tab Workflows**: Save checkpoints, undo refinements, clone/copy matches across search tabs, multi-select results, and paginate through compact binary IPC buffers.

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
  - Zero-FD V2P page residency verification (`HMKPM_MAGIC_V2P_BATCH`), hugepage coalescing, Lockless read-only mode handling, bundled `.kpm` module export, and runtime `/proc` `fsnotify` mode/caller-UID configuration (lazy attach-once).

- ✏️ **Real-Time Memory Editing & Freeze Engine**:
  - Single and batch memory writing with physical RAM page validation.
  - Low-overhead native background thread maintaining locked values at configurable intervals (default: 100ms).

- 📱 **Modern Floating Overlay UI**:
  - Fully resizable and movable overlay built with Jetpack Compose Material 3.
  - **Integrated Contextual Virtual Keyboard**: Custom QWERTY, Numeric, and Hexadecimal input without triggering system IME displacements.

---

## 📚 Technical Documentation

Deep-dive documentation for all core subsystems is available online at **[yervant7.github.io/HuntMemory](https://yervant7.github.io/HuntMemory/)** or in the [`docs/`](docs/) directory:

- 🏛️ **[System Architecture](docs/architecture.md)** — Architectural layers, lifecycle management, and IPC mechanics.
- ⚡ **[Memory Scanning Engine](docs/memory-scanning.md)** — SIMD vectorization, chunked reading pipelines, and scan modes.
- 📜 **[Lua Scripting & Canvas](docs/lua-scripting.md)** — Lua 5.4 runtime, `hmem.*` API, and real-time 2D Canvas telemetry overlay.
- 🛡️ **[HMKPM Kernel Protocol](docs/kernel-protocol.md)** — KernelPatch module specifications, struct layouts, and syscall definitions.
- 🛠️ **[Building & Setup Guide](docs/building.md)** — Toolchain requirements, Gradle build tasks, and debugging tips.

---

## 📂 Repository Structure

```text
HuntMemory/
├── AGENTS.md                                   # Project rules and architectural guidelines
├── GEMINI.md                                   # Engineering context & architecture summary
├── LICENSE                                     # GNU General Public License v3.0
├── README.md                                   # Project overview and quick start
├── docs/                                       # In-depth technical documentation
│   ├── architecture.md                         # System architecture and multi-tier design
│   ├── building.md                             # Toolchain prerequisites and build guide
│   ├── index.md                                # Documentation homepage & portal
│   ├── kernel-protocol.md                      # HMKPM v3.3.0 kernel communication protocol
│   ├── license.md                              # License summary & third-party credits
│   ├── lua-scripting.md                        # Lua 5.4 scripting & Canvas overlay API
│   ├── memory-scanning.md                      # SIMD scanning engine and data types
│   └── requirements.txt                        # MkDocs documentation build requirements
├── app/
│   ├── build.gradle.kts                        # Android build script, cargo-ndk & HMKPM asset download
│   ├── proguard-rules.pro                      # Minimal R8 keep rules for JNI callbacks
│   ├── src/main/
│   │   ├── AndroidManifest.xml                 # App manifest & permissions
│   │   ├── aidl/com/yervant/huntmem/
│   │   │   ├── IHMemService.aidl               # RootService AIDL IPC contract (binary pipeline)
│   │   │   └── ILuaUiCallback.aidl             # Reverse Lua -> UI Binder callback contract
│   │   ├── hmem/                               # Rust core workspace
│   │   │   ├── Cargo.toml                      # Workspace config, fat LTO & strict lints
│   │   │   └── hmem_jni/
│   │   │       ├── Cargo.toml                  # Native dependencies (rust-version = 1.90)
│   │   │       └── src/
│   │   │           ├── lib.rs                  # JNI boundary & session manager
│   │   │           ├── kpm.rs                  # HMKPM v3.3.0 kernel client (syscall 148)
│   │   │           ├── scanner.rs              # NEON SIMD & in-kernel memory scanner
│   │   │           ├── editor.rs               # Memory editor & freeze engine
│   │   │           ├── script.rs               # Lua 5.4 engine & hmem.* API
│   │   │           ├── maps.rs                 # Layer 2 VMA / /proc/<pid>/maps parser & classifier
│   │   │           ├── v2p.rs                  # Zero-FD V2P page residency inspector
│   │   │           ├── types.rs                # C-ABI structs and supported data types
│   │   │           └── logger.rs               # Android logcat bridge
│   │   └── kotlin/com/yervant/huntmem/
│   │       ├── HuntMemApp.kt                   # Application entry point
│   │       ├── backend/                        # Root service, IPC, repositories & native bridge
│   │       │   ├── AttachedProcessRepository.kt # Active target process StateFlow
│   │       │   ├── HMemService.kt              # libsu RootService with caller UID checks
│   │       │   ├── HMemServiceConnection.kt    # Service lifecycle & serialized flag sync
│   │       │   ├── KpmAssetExporter.kt         # Bundled HMKPM .kpm asset exporter
│   │       │   ├── LuaScriptRepository.kt      # Script persistence & presets
│   │       │   ├── MemoryEditor.kt             # Batch write & freeze helpers
│   │       │   ├── MemoryEngine.kt             # High-level memory scan orchestrator
│   │       │   ├── MemoryModels.kt             # Domain models & binary decoders
│   │       │   ├── MemoryScanManager.kt        # Scan session & checkpoint manager
│   │       │   ├── NativeBridge.kt             # @FastNative JNI & Binder wrappers
│   │       │   └── ShellProcessProvider.kt     # Process discovery & enumeration
│   │       └── ui/                             # Jetpack Compose UI
│   │           ├── DisclaimerActivity.kt       # Initial disclaimer launcher activity
│   │           ├── FsnotifyAppPickerDialog.kt  # Caller-UID allowlist app picker
│   │           ├── LocaleManager.kt            # Runtime app locale switching
│   │           ├── LuaScriptImportActivity.kt  # SAF script importer activity
│   │           ├── MainActivity.kt             # Setup & permission verification
│   │           ├── MainScreen.kt               # Status dashboard, HMKPM dialog & fsnotify controls
│   │           ├── OverlayPreferences.kt       # Overlay state persistence
│   │           ├── OverlayService.kt           # Floating overlay lifecycle service
│   │           ├── OverlayUI.kt                # Main Compose overlay container
│   │           ├── compat/                     # OEM battery/pop-up compatibility helper
│   │           ├── credits/                    # Open-source dependencies & licenses screen
│   │           ├── keyboard/                   # Integrated virtual keyboard (QWERTY/NUM/HEX)
│   │           ├── overlay/
│   │           │   ├── LuaCanvasOverlay.kt     # Real-time GPU Canvas overlay renderer
│   │           │   └── tabs/                   # UI tabs (Process, Scan, Table, Lua, Settings)
│   │           │       ├── AddressTableTab.kt  # Frozen & saved address manager
│   │           │       ├── HuntSettings.kt     # Region, engine & HMKPM scan flag settings
│   │           │       ├── LuaScriptRunner.kt  # Async Lua execution coordinator
│   │           │       ├── LuaScriptTab.kt     # Lua script editor & console
│   │           │       ├── LuaUiBridge.kt      # Dynamic UI & Canvas dispatcher
│   │           │       ├── MemoryScanRunner.kt # OverlayService-scoped scan runner
│   │           │       ├── MemoryScanTab.kt    # Memory scanner & filter UI
│   │           │       ├── MemoryScanUtils.kt  # Input expression parser & syntax helpers
│   │           │       ├── ProcessSelectionTab.kt # Process selector
│   │           │       └── ProcessViewModel.kt # Lifecycle-aware process list ViewModel
│   │           └── theme/                      # Material 3 styling & typography
```

---

## 🛠️ Quick Build Guide

### Prerequisites
- **Android SDK**: `compileSdk = 37`, `minSdk = 29`, NDK `30.0.16248370`
- **JDK**: Java 21 LTS
- **Rust**: Rust 2024 Edition (`rustup target add aarch64-linux-android`)
- **cargo-ndk**: `cargo install cargo-ndk`

### Compiling the APK
Gradle automatically builds the Rust native shared library (`libhmem_jni.so`) during the build lifecycle:

```bash
# Debug build
.\gradlew assembleDebug

# Release build
.\gradlew assembleRelease
```

For detailed instructions, refer to the [Building Guide](docs/building.md).

---

## 📜 License

HuntMemory is licensed under the **GNU General Public License v3.0 (GPLv3)**. See the [LICENSE](LICENSE) file for details.
