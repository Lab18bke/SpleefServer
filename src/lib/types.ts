export type Confidence = "unknown" | "low" | "medium" | "high";
export type Theme = "panorama" | "deepslate" | "classic";
export type RuntimeMode = "auto" | "manual";
export type ServerStatus = "stopped" | "starting" | "running" | "stopping" | "crashed" | "recovering" | "error";
export type Suitability = "recommended" | "compatible" | "unverified" | "tooOld" | "tooNew";

export interface AppError {
  code: string;
  message: string;
  detail?: string;
  data?: Record<string, unknown>;
}

export interface JarInspection {
  softwareId: string;
  softwareName: string;
  minecraftVersion: string | null;
  versionConfidence: Confidence;
  versionSource: string | null;
  loaderVersion: string | null;
  mainClass: string | null;
  classFileMajor: number | null;
  classFileJava: number | null;
  declaredJava: number | null;
  notes: string[];
}

export interface JavaRequirement {
  minimum: number;
  recommended: number;
  maximum: number | null;
  compatible: number[];
  confidence: Confidence;
  reasons: string[];
  databaseRevision: string;
}

export interface Instance {
  id: string;
  name: string;
  directory: string;
  originalJarName: string;
  jarSize: number;
  jarSha256: string;
  detection: JarInspection;
  requirement: JavaRequirement;
  runtimeMode: RuntimeMode;
  runtimeMajor: number | null;
  minRamMb: number;
  maxRamMb: number;
  jvmArgs: string[];
  jvmPreset: string;
  serverArgs: string[];
  jarTrusted: boolean;
  createdAt: number;
  lastStartedAt: number | null;
  motd: string | null;
  iconRevision: number | null;
  effectiveRuntime: number;
  runtimeAutomatic: boolean;
  runtimeInstalled: boolean;
  eulaAccepted: boolean;
  attentionReason: string | null;
}

export interface RuntimeRecord {
  major: number;
  vendor: string;
  distribution: string;
  version: string;
  releaseName: string;
  imageType: string;
  architecture: string;
  directory: string;
  javaPath: string;
  sizeBytes: number;
  installedAt: number;
  verifiedAt: number | null;
  verified: boolean;
  verificationMessage: string | null;
}

export interface RuntimeView extends RuntimeRecord {
  inUse: boolean;
  usedBy: string[];
}

export interface RemoteRuntime {
  major: number;
  imageType: string;
  releaseName: string;
  version: string;
  sizeBytes: number;
  fileName: string;
}

export interface RuntimeProgress {
  major: number;
  phase: "resolving" | "downloading" | "verifying" | "extracting" | "validating" | "installed" | "failed" | "cancelled";
  downloadedBytes: number;
  totalBytes: number;
  bytesPerSecond: number;
  extractedEntries: number;
  totalEntries: number;
  message: string | null;
}

export interface PingResult {
  onlinePlayers: number;
  maxPlayers: number;
  versionName: string | null;
  protocol: number | null;
  motd: string | null;
  latencyMs: number;
  sample: string[];
}

export interface ProcessUsage {
  workingSetBytes: number;
  privateBytes: number;
  cpuPercent: number | null;
}

export interface ServerSnapshot {
  instanceId: string;
  status: ServerStatus;
  pid: number | null;
  supervisorPid: number;
  startedAtMs: number;
  runtimeMajor: number;
  maxRamMb: number;
  ping: PingResult | null;
  usage: ProcessUsage | null;
  consoleAvailable: boolean;
  reconnected: boolean;
  historyTruncated: boolean;
  stopRequestedAtMs: number | null;
}

export interface Outcome {
  status: ServerStatus;
  message: string;
  exitCode: number | null;
  atMs: number;
}

export interface ServerOverview {
  active: ServerSnapshot | null;
  outcomes: Record<string, Outcome>;
}

export interface ConsoleLine {
  seq: number;
  stream: "stdout" | "stderr" | "system" | "input";
  text: string;
  timestampMs: number;
}

export interface ConsoleBatch {
  instanceId: string;
  lines: ConsoleLine[];
  reset: boolean;
}

export interface AppSettings {
  theme: Theme;
  defaultMinRamMb: number;
  defaultMaxRamMb: number;
  consoleTimestamps: boolean;
  confirmStop: boolean;
  confirmFileDelete: boolean;
  uiSounds: boolean;
  panoramaMotion: boolean;
  textureSource: string | null;
}

export interface StorageInfo {
  root: string;
  defaultRoot: string;
  isDefault: boolean;
  instancesDir: string;
  runtimesDir: string;
}

export interface StorageUsage {
  instancesBytes: number;
  runtimesBytes: number;
  assetsBytes: number;
  otherBytes: number;
  freeBytes: number | null;
}

export interface MigrationResult {
  info: StorageInfo;
  cleanupWarning: string | null;
}

export interface PickedLocation {
  token: string;
  path: string;
  target: string;
}

export interface TextureStatus {
  ready: boolean;
  version: string | null;
  origin: string | null;
  hasPanorama: boolean;
  hasFont: boolean;
  hasSounds: boolean;
  fileCount: number;
  revision: number;
  busy: boolean;
  message: string | null;
}

export interface LocalVersion {
  id: string;
  kind: string;
  releaseTime: string;
}

export interface MemoryStatus {
  totalBytes: number;
  availableBytes: number;
}

export interface Notice {
  id: string;
  kind: "info" | "success" | "warning" | "error";
  title: string;
  message: string;
  instanceId: string | null;
}

export interface Bootstrap {
  version: string;
  settings: AppSettings;
  storage: StorageInfo;
  textures: TextureStatus;
  overview: ServerOverview;
  notices: Notice[];
  memory: MemoryStatus;
  eulaUrl: string;
  compatibilityRevision: string;
}

export interface PickedJar {
  token: string;
  fileName: string;
  size: number;
}

export interface FileEntry {
  name: string;
  path: string;
  kind: "file" | "directory" | "link";
  size: number;
  modifiedMs: number | null;
  isWorld: boolean;
  editable: boolean;
  protected: boolean;
}

export interface DirectoryListing {
  path: string;
  entries: FileEntry[];
}

export interface TextDocument {
  path: string;
  content: string;
  lineEnding: "crlf" | "lf";
  modifiedMs: number | null;
  size: number;
}

export interface UploadResult {
  imported: string[];
  conflicts: string[];
  token: string | null;
}

export interface DeleteInspection {
  isDirectory: boolean;
  containsWorld: boolean;
}

export interface ResolvedRuntime {
  major: number;
  javaPath: string;
  automatic: boolean;
  suitability: Suitability;
  record: RuntimeRecord;
}

export interface LaunchPreview {
  program: string | null;
  args: string[];
  workingDirectory: string;
  display: string;
  runtime: ResolvedRuntime | null;
  missingRuntime: number | null;
  automatic: boolean;
}

export interface StartupConfigUpdate {
  runtimeMode: RuntimeMode;
  runtimeMajor: number | null;
  minRamMb: number;
  maxRamMb: number;
  jvmArgs: string[];
  jvmPreset: string;
  serverArgs: string[];
}

export interface ArgumentTest {
  ok: boolean;
  output: string;
}

export interface LanAddress {
  address: string;
  interface: string;
  preferred: boolean;
}

export interface ConnectionInfo {
  port: number;
  localAddress: string;
  lanAddresses: LanAddress[];
}

export interface DragPayload {
  kind: "enter" | "over" | "drop" | "leave";
  token: string | null;
  names: string[];
  x: number;
  y: number;
}

export interface CopyProgress {
  token: string;
  copied: number;
  total: number;
}

export interface TextureProgress {
  stage: string;
  downloadedBytes: number;
  totalBytes: number;
}
