import { invoke } from "@tauri-apps/api/core";
import type {
  AppError,
  AppSettings,
  ArgumentTest,
  Bootstrap,
  ConnectionInfo,
  ConsoleLine,
  DeleteInspection,
  DirectoryListing,
  Instance,
  LaunchPreview,
  LocalVersion,
  MemoryStatus,
  MigrationResult,
  Notice,
  PickedJar,
  PickedLocation,
  RemoteRuntime,
  RuntimeRecord,
  RuntimeView,
  ServerOverview,
  ServerSnapshot,
  StartupConfigUpdate,
  StorageInfo,
  StorageUsage,
  TextDocument,
  TextureStatus,
  UploadResult,
} from "./types";

export function toAppError(error: unknown): AppError {
  if (error && typeof error === "object" && "message" in error && "code" in error) {
    return error as AppError;
  }
  if (typeof error === "string") return { code: "unknown", message: error };
  if (error instanceof Error) return { code: "unknown", message: error.message };
  return { code: "unknown", message: "Something went wrong." };
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw toAppError(error);
  }
}

export const api = {
  bootstrap: () => call<Bootstrap>("app_bootstrap"),
  takeNotices: () => call<Notice[]>("app_take_notices"),
  exit: (stopServer: boolean) => call<void>("app_exit", { stopServer }),
  memory: () => call<MemoryStatus>("system_memory"),
  connection: () => call<ConnectionInfo>("connection_details"),
  openAppData: () => call<void>("open_app_data_dir"),
  openInstancesDir: () => call<void>("open_instances_dir"),
  openInstanceDir: (id: string) => call<void>("open_instance_dir", { id }),
  openEula: () => call<void>("open_eula"),
  updateSettings: (settings: AppSettings) => call<AppSettings>("settings_update", { settings }),

  textureStatus: () => call<TextureStatus>("textures_status"),
  textureVersions: () => call<LocalVersion[]>("textures_local_versions"),
  importTextures: (version: string | null) => call<TextureStatus>("textures_import_local", { version }),
  downloadTextures: () => call<TextureStatus>("textures_download_official"),

  instances: () => call<Instance[]>("instances_list"),
  instance: (id: string) => call<Instance>("instance_get", { id }),
  pickJar: () => call<PickedJar | null>("pick_server_jar"),
  describeDroppedJar: (token: string) => call<PickedJar>("describe_dropped_jar", { token }),
  createInstance: (request: { name: string; jarToken: string; minRamMb: number; maxRamMb: number }) =>
    call<Instance>("instance_create", { request }),
  renameInstance: (id: string, name: string) => call<Instance>("instance_rename", { id, name }),
  deleteInstance: (id: string) => call<void>("instance_delete", { id }),
  trustJar: (id: string) => call<Instance>("instance_trust_jar", { id }),
  updateStartup: (id: string, update: StartupConfigUpdate) => call<Instance>("instance_update_startup", { id, update }),
  preview: (id: string) => call<LaunchPreview>("instance_preview", { id }),
  jvmPreset: (preset: string, javaMajor: number, maxRamMb: number) =>
    call<string[]>("instance_jvm_preset", { preset, javaMajor, maxRamMb }),
  testJvmArgs: (javaMajor: number, args: string[]) => call<ArgumentTest>("instance_test_jvm_args", { javaMajor, args }),
  eulaStatus: (id: string) => call<boolean>("instance_eula_status", { id }),
  acceptEula: (id: string) => call<void>("instance_accept_eula", { id }),
  clearAttention: (id: string) => call<void>("instance_clear_attention", { id }),

  overview: () => call<ServerOverview>("server_overview"),
  start: (id: string) => call<ServerSnapshot>("server_start", { id }),
  stop: (id: string) => call<void>("server_stop", { id }),
  forceStop: (id: string) => call<void>("server_force_stop", { id }),
  sendCommand: (id: string, command: string) => call<void>("server_send_command", { id, command }),
  console: (id: string) => call<ConsoleLine[]>("server_console", { id }),
  clearConsole: (id: string) => call<void>("server_clear_console", { id }),

  listFiles: (id: string, path: string) => call<DirectoryListing>("files_list", { id, path }),
  readFile: (id: string, path: string) => call<TextDocument>("files_read", { id, path }),
  writeFile: (id: string, path: string, content: string, lineEnding: string, expectedModifiedMs: number | null) =>
    call<TextDocument>("files_write", { id, path, content, lineEnding, expectedModifiedMs }),
  createDirectory: (id: string, parent: string, name: string) => call<string>("files_create_dir", { id, parent, name }),
  createFile: (id: string, parent: string, name: string) => call<string>("files_create_file", { id, parent, name }),
  renameFile: (id: string, path: string, newName: string) => call<string>("files_rename", { id, path, newName }),
  inspectDelete: (id: string, path: string) => call<DeleteInspection>("files_inspect_delete", { id, path }),
  deleteFile: (id: string, path: string) => call<void>("files_delete", { id, path }),
  pickUpload: (id: string, parent: string) => call<UploadResult | null>("files_pick_upload", { id, parent }),
  importToken: (id: string, parent: string, token: string, overwrite: boolean) =>
    call<UploadResult>("files_import_token", { id, parent, token, overwrite }),
  downloadFile: (id: string, path: string) => call<boolean>("files_download", { id, path }),
  absolutePath: (id: string, path: string) => call<string>("files_absolute_path", { id, path }),

  runtimes: () => call<RuntimeView[]>("runtimes_list"),
  remoteRuntime: (major: number) => call<RemoteRuntime>("runtime_remote_info", { major }),
  installRuntime: (major: number) => call<RuntimeRecord>("runtime_install", { major }),
  cancelRuntime: (major: number) => call<boolean>("runtime_cancel", { major }),
  runtimeDownloads: () => call<number[]>("runtime_downloads"),
  verifyRuntime: (major: number) => call<RuntimeRecord>("runtime_verify", { major }),
  removeRuntime: (major: number) => call<void>("runtime_remove", { major }),

  storageInfo: () => call<StorageInfo>("storage_info"),
  storageUsage: () => call<StorageUsage>("storage_usage"),
  pickStorageLocation: () => call<PickedLocation | null>("storage_pick_location"),
  migrateStorage: (token: string) => call<MigrationResult>("storage_migrate", { token }),
};
