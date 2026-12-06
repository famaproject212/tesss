# Motion Studio — Rust core + TypeScript UI

Editor motion graphics gaya **Keyflow** (timeline/keyframe/graph editor) dengan efek berat ala **Alight Motion**.

```
motion-studio/
├─ crates/motion_core/      ← engine Rust (tanpa dependensi UI; bisa jadi WASM)
│  └─ src/ math · easing · animated · model · frame · effects · raster · render · export · engine
├─ src-tauri/               ← shell Tauri 2 (IPC biner)
└─ ui/src/                  ← TypeScript: types · bridge · store · viewport · timeline · curveEditor · effectStack
```

> **Status verifikasi:** kode TypeScript lolos `tsc --strict`. Kode Rust **belum dikompilasi** (toolchain tidak tersedia
> saat dibuat) — jalankan `cargo test -p motion_core` dulu; perbaikan kecil kompilasi mungkin diperlukan.
> Termasuk unit test: easing, keyframe, matriks, render, roundtrip JSON, parenting siklik, undo coalescing, kontrak JSON command.

## 1. Arsitektur & alur data

```
 ┌──────────── TypeScript (WebView) ────────────┐        ┌──────────────── Rust ────────────────┐
 │ Timeline · Curve Editor · Inspector · Gizmo  │        │  Engine (Arc<Project>, undo/redo)     │
 │            EditorStore (UI state)            │ invoke │   Command → apply (atomik)            │
 │  dispatch(Command) ───────────────────────────────────▶   snapshot ◀─ render_preview(t,scale) │
 │  ◀──────── Project (JSON snapshot) ──────────│        │  render_frame ─▶ Effect chain ─▶ blend │
 │  Viewport: putImageData(RGBA8 biner) ◀───────────────────  spawn_export ─▶ FrameSink (ffmpeg)  │
 └───────────────────────────────────────────────┘        └───────────────────────────────────────┘
```

**Pilihan transport: Tauri 2 (desktop) sebagai target utama.**
| Opsi | Kelebihan | Kekurangan |
|---|---|---|
| **Tauri IPC (dipilih)** | Rust native penuh: multi-thread, wgpu, ffmpeg, akses file; respons biner (`ipc::Response`) tanpa base64 | Hanya desktop/mobile Tauri |
| WASM + Web Worker | Jalan di browser, tanpa instalasi | Single-thread tanpa `SharedArrayBuffer`+COOP/COEP, tidak ada ffmpeg native, memori terbatas |
| Electron + N-API | Ekosistem besar | Biner besar, bridging lebih berat |

Karena `motion_core` tidak bergantung pada UI/OS, `EngineBridge` (bridge.ts) bisa punya implementasi kedua (WASM) tanpa mengubah UI.

**State proyek:** Rust = *single source of truth*. UI tidak memutasi proyek; ia mengirim `Command` (JSON, tipe di `types.ts` ↔ `engine.rs`)
dan menerima snapshot baru. Command diterapkan **atomik** pada salinan; gagal ⇒ state tak berubah. Undo/redo = tumpukan `Arc<Project>`;
drag kontinu memakai token `coalesce` agar jadi satu langkah undo. Format simpan = JSON proyek yang sama (`Project`), versi di field `version`.

**Anti-lag UI:**
1. Render selalu di thread pool Rust (`spawn_blocking`); thread UI hanya menerima bytes.
2. Viewport *latest-wins*: maksimal 1 render in-flight, permintaan baru menimpa yang tertunda ⇒ scrubbing tidak menumpuk antrean.
3. Preview skala adaptif (viewport size × 0.5 saat playback); export selalu skala penuh.
4. Drag gizmo/slider di-throttle ke 1 command per animation frame (`store.setProp`).
5. Export: pipeline 2 tahap (render ∥ encode) dengan `sync_channel(3)` — UI hanya polling progress.

## 2. Skema data (ringkas)
`Project{width,height,fps,duration,background,motionBlur,layers[]}` · `Layer{id,kind,parent,inPoint,outPoint,visible,locked,solo,blend,transform,effects[],mask}`
· `LayerKind = shape | text | media | null | group` · `Animated<T>{base,keys[]}` · `Keyframe{t,value,easing}` (easing dimiliki keyframe awal segmen)
· `Easing = hold | linear | smoothstep | bezier{x1,y1,x2,y2}` (y boleh overshoot) · `Effect{id,enabled,type,…param Animated}`.
Detail lengkap: `crates/motion_core/src/model.rs` ↔ `ui/src/types.ts`.

## 3. Rendering & efek
Urutan per layer: raster (SDF shape / tekstur) → **effect chain berurutan** → mask → opacity+blend ke canvas.
Buffer `f32` linear premultiplied (HDR; glow/exposure tidak clipping), konversi ke sRGB hanya saat output (LUT).
Efek: **Shake**, **Turbulent/Wave** (fBm 3D), **Color/Exposure**, **Glow** (3× box blur separabel), **Tile/Mirror**, **RGB Split**;
**Motion Blur** = rata-rata sub-frame di jendela shutter (evaluator keyframe sub-frame).
Tambah efek baru: struct param + `impl EffectProcessor` + 1 varian `EffectKind` + 1 entri registry di `effectStack.ts`.

**Trade-off sadar:** CPU-first (mudah diuji, deterministik untuk export) dengan antarmuka `paint`/`EffectProcessor` yang siap dipindah ke compute shader;
buffer penuh per layer (sederhana, tapi boros memori — lihat roadmap); tanpa mipmap; warna di-interpolasi di sRGB (sesuai ekspektasi editor), komposit di linear.

## 4. Menjalankan
```
cargo test -p motion_core                 # uji core
cd ui && npm i && npm run typecheck       # uji tipe UI
npm create tauri-app@latest               # scaffold tauri.conf.json/build.rs, lalu pakai src-tauri/src/main.rs + ui/
```
Export butuh `ffmpeg` di PATH. `Providers::null()` ⇒ layer teks/media belum tampil sampai `MediaProvider`/`TextRasterizer` disambung.

## 5. Roadmap
| M | Target | Isi |
|---|---|---|
| **M0** (kode ini) | Prototype jalan | model, keyframe/easing, 6 efek, blend, mask, motion blur, export ffmpeg, timeline/curve/inspector/gizmo |
| **M1** | Media & teks | `MediaProvider` (ffmpeg decode + cache frame + proxy), `TextRasterizer` (cosmic-text), audio track + mux, simpan/buka file proyek |
| **M2** | Performa | bbox/tile per layer (hindari buffer penuh), buffer pool, cache frame (kunci: revisi proyek+waktu+skala), cache hasil efek statis, preview adaptif (turunkan skala bila >frame budget), rayon |
| **M3** | GPU | backend wgpu (rgba16float): raster, blend, efek sebagai compute/fragment pass; fusi pass (color grade + glow composite); CPU tetap sebagai referensi test (golden image) |
| **M4** | Fitur animasi lanjut | path/spatial bezier untuk posisi, shape path + trim/stroke, graph editor nilai/kecepatan per properti, multi-select & copy keyframe, snapping, ripple keyframe saat geser layer |
| **M5** | Paritas Alight/Keyflow | preset/efek (import-export), expression ringan, camera 3D/parallax, pin/warp mesh, LUT, chroma key, track matte, adjustment layer, kerangka plugin efek |
| **M6** | Kualitas rilis | undo berbasis inverse-command/struktur persisten, autosave, crash recovery, benchmark CI, target mobile (Tauri mobile / port native) |

**Optimasi efek berat (urut dampak):** (1) hindari proses piksel kosong via bbox + ROI efek (glow/blur diperluas margin radius saja),
(2) cache hasil per layer bila tidak ada keyframe pada rentang waktu, (3) blur berbasis downsample-piramida untuk radius besar,
(4) turunkan sampel motion blur/oktaf noise di preview, (5) fusi pass di GPU, (6) tile-based parallelism + work stealing.
