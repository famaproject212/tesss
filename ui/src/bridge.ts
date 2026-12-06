import type { Command, ExportProgress, ExportSpec, Project } from './types';

export interface PreviewFrame { width: number; height: number; rgba: Uint8ClampedArray }

/** Kontrak UI ↔ engine. Implementasi: Tauri (desktop), WASM+Worker (web) — UI tidak peduli. */
export interface EngineBridge {
  getProject(): Promise<Project>;
  loadProject(p: Project): Promise<Project>;
  dispatch(cmd: Command, coalesce?: string): Promise<Project>;
  undo(): Promise<Project>;
  redo(): Promise<Project>;
  renderPreview(time: number, scale: number): Promise<PreviewFrame>;
  startExport(spec: ExportSpec): Promise<string>;
  exportStatus(id: string): Promise<ExportProgress | null>;
  cancelExport(id: string): Promise<void>;
}

export class TauriBridge implements EngineBridge {
  private invoke!: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
  private ready = import('@tauri-apps/api/core').then((m) => { this.invoke = m.invoke as never; });

  private async call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
    await this.ready;
    return this.invoke<T>(cmd, args);
  }
  getProject() { return this.call<Project>('get_project'); }
  loadProject(project: Project) { return this.call<Project>('load_project', { project }); }
  dispatch(command: Command, coalesce?: string) { return this.call<Project>('dispatch', { command, coalesce: coalesce ?? null }); }
  undo() { return this.call<Project>('undo'); }
  redo() { return this.call<Project>('redo'); }
  startExport(spec: ExportSpec) { return this.call<string>('start_export', { spec }); }
  exportStatus(id: string) { return this.call<ExportProgress | null>('export_status', { id }); }
  cancelExport(id: string) { return this.call<void>('cancel_export', { id }); }

  /** Respons biner: [u32 w][u32 h][RGBA8…] — tanpa JSON/base64. */
  async renderPreview(time: number, scale: number): Promise<PreviewFrame> {
    const buf = await this.call<ArrayBuffer>('render_preview', { time, scale });
    const dv = new DataView(buf);
    const width = dv.getUint32(0, true), height = dv.getUint32(4, true);
    return { width, height, rgba: new Uint8ClampedArray(buf, 8, width * height * 4) };
  }
}
