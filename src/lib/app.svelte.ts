import { listen } from "@tauri-apps/api/event";
import { api, toAppError } from "./api";
import { textures } from "./textures.svelte";
import type {
  AppError,
  AppSettings,
  ConsoleBatch,
  ConsoleLine,
  DragPayload,
  Instance,
  MemoryStatus,
  Notice,
  RuntimeProgress,
  ServerOverview,
  ServerStatus,
  StorageInfo,
  TextureStatus,
} from "./types";

export type InstanceTab = "overview" | "console" | "files" | "startup";
export type SettingsSection = "general" | "runtimes" | "storage" | "textures" | "about";

export type Route =
  | { name: "home" }
  | { name: "create" }
  | { name: "instance"; id: string; tab: InstanceTab }
  | { name: "settings"; section: SettingsSection };

export interface Toast {
  id: number;
  kind: "info" | "success" | "warning" | "error";
  title: string;
  message: string;
  icon: string;
}

type ModalBody =
  | { kind: "confirm"; title: string; message: string; detail?: string; confirmLabel: string; danger: boolean; resolve: (ok: boolean) => void }
  | { kind: "eula"; instanceName: string; resolve: (ok: boolean) => void }
  | { kind: "trust"; instance: Instance; resolve: (ok: boolean) => void }
  | { kind: "runtime"; major: number; reason: string; autoStart: boolean; resolve: (ok: boolean) => void }
  | { kind: "close"; serverName: string; resolve: (choice: "keep" | "stop" | "cancel") => void }
  | { kind: "prompt"; title: string; label: string; value: string; confirmLabel: string; resolve: (value: string | null) => void };

export type Modal = ModalBody & { id: number };

const CONSOLE_LIMIT = 3000;

export type PendingAction = "start" | "stop" | "force" | "delete";

const DEFAULT_SETTINGS: AppSettings = {
  theme: "panorama",
  defaultMinRamMb: 1024,
  defaultMaxRamMb: 4096,
  consoleTimestamps: true,
  confirmStop: true,
  confirmFileDelete: true,
  uiSounds: true,
  panoramaMotion: true,
  textureSource: null,
};

class AppStore {
  ready = $state(false);
  bootError = $state<string | null>(null);
  version = $state("");
  eulaUrl = $state("");
  compatibilityRevision = $state("");
  settings = $state.raw<AppSettings>({ ...DEFAULT_SETTINGS });
  storage = $state.raw<StorageInfo | null>(null);
  memory = $state.raw<MemoryStatus>({ totalBytes: 0, availableBytes: 0 });
  instances = $state.raw<Instance[]>([]);
  overview = $state.raw<ServerOverview>({ active: null, outcomes: {} });
  runtimeProgress = $state.raw<Record<number, RuntimeProgress>>({});
  route = $state.raw<Route>({ name: "home" });
  toasts = $state.raw<Toast[]>([]);
  modals = $state.raw<Modal[]>([]);
  consoles = $state.raw<Record<string, ConsoleLine[]>>({});
  drag = $state.raw<DragPayload | null>(null);
  pending = $state.raw<Record<string, PendingAction>>({});
  dropHandler: ((payload: DragPayload) => void) | null = null;
  private toastId = 0;
  private modalId = 0;
  private dirtyGuard: (() => Promise<boolean>) | null = null;
  private navigating = false;

  async init() {
    try {
      await this.listenAll();
      const boot = await api.bootstrap();
      this.version = boot.version;
      this.eulaUrl = boot.eulaUrl;
      this.compatibilityRevision = boot.compatibilityRevision;
      this.settings = boot.settings;
      this.storage = boot.storage;
      this.memory = boot.memory;
      this.overview = boot.overview;
      await textures.apply(boot.textures);
      this.applyTheme();
      await this.refreshInstances();
      for (const notice of boot.notices) this.showNotice(notice);
      for (const major of await api.runtimeDownloads()) {
        this.runtimeProgress = { ...this.runtimeProgress, [major]: this.emptyProgress(major) };
      }
      this.ready = true;
      const late = await api.takeNotices();
      for (const notice of late) this.showNotice(notice);
    } catch (error) {
      this.bootError = toAppError(error).message;
    }
  }

  private emptyProgress(major: number): RuntimeProgress {
    return {
      major,
      phase: "resolving",
      downloadedBytes: 0,
      totalBytes: 0,
      bytesPerSecond: 0,
      extractedEntries: 0,
      totalEntries: 0,
      message: null,
    };
  }

  private async listenAll() {
    await listen<ServerOverview>("server://overview", (event) => {
      const previous = this.overview.active;
      this.overview = event.payload;
      const next = event.payload.active;
      if (previous && next && previous.instanceId === next.instanceId && previous.status !== "running" && next.status === "running") {
        const name = this.instanceName(next.instanceId);
        this.toast("success", "Server Started!", `${name} is ready for players.`, "item/diamond_shovel.png");
        textures.play("orb", this.settings.uiSounds, 0.25);
      }
      if (previous && (!next || next.instanceId !== previous.instanceId)) {
        const outcome = event.payload.outcomes[previous.instanceId];
        const name = this.instanceName(previous.instanceId);
        if (outcome?.status === "crashed") this.toast("error", "Server crashed", `${name}: ${outcome.message}`, "block/tnt_side.png");
        else if (outcome?.status === "stopped") this.toast("info", "Server stopped", `${name} has shut down.`, "item/clock_00.png");
        void this.refreshInstances();
      }
    });
    await listen<ConsoleBatch>("server://console", (event) => {
      const { instanceId, lines, reset } = event.payload;
      const existing = reset ? [] : (this.consoles[instanceId] ?? []);
      const lastSeq = existing.length ? existing[existing.length - 1]!.seq : 0;
      const fresh = lines.filter((line) => line.seq > lastSeq);
      const merged = existing.concat(fresh);
      const trimmed = merged.length > CONSOLE_LIMIT ? merged.slice(merged.length - CONSOLE_LIMIT) : merged;
      this.consoles = { ...this.consoles, [instanceId]: trimmed };
    });
    await listen<{ instanceId: string }>("server://eula", (event) => {
      void this.handleEulaExit(event.payload.instanceId);
    });
    await listen<RuntimeProgress>("runtime://progress", (event) => {
      const progress = event.payload;
      if (progress.phase === "installed" || progress.phase === "cancelled" || progress.phase === "failed") {
        const next = { ...this.runtimeProgress };
        delete next[progress.major];
        this.runtimeProgress = next;
        if (progress.phase === "installed") {
          this.toast("success", "Java Installed!", `Java ${progress.major} is ready to use.`, "item/experience_bottle.png");
          void this.refreshInstances();
        }
      } else {
        this.runtimeProgress = { ...this.runtimeProgress, [progress.major]: progress };
      }
    });
    await listen<TextureStatus>("textures://changed", (event) => {
      void textures.apply(event.payload).then(() => this.applyTheme());
    });
    await listen<Notice>("app://notice", (event) => this.showNotice(event.payload));
    await listen<DragPayload>("app://drag", (event) => {
      const payload = event.payload;
      if (payload.kind === "leave") this.drag = null;
      else if (payload.kind === "drop") {
        this.drag = null;
        this.dropHandler?.(payload);
      } else if (payload.kind === "enter") this.drag = payload;
      else if (this.drag) this.drag = { ...this.drag, x: payload.x, y: payload.y };
    });
    await listen("app://close-requested", () => {
      void this.requestClose();
    });
  }

  applyTheme() {
    const root = document.documentElement;
    root.dataset.theme = this.settings.theme;
    root.classList.toggle("still", !this.settings.panoramaMotion);
  }

  instanceName(id: string): string {
    return this.instances.find((instance) => instance.id === id)?.name ?? "The server";
  }

  instance(id: string): Instance | undefined {
    return this.instances.find((instance) => instance.id === id);
  }

  statusOf(id: string): ServerStatus {
    const active = this.overview.active;
    if (active && active.instanceId === id) return active.status;
    const outcome = this.overview.outcomes[id];
    if (outcome && (outcome.status === "crashed" || outcome.status === "error")) return outcome.status;
    return "stopped";
  }

  busy(id: string): PendingAction | null {
    return this.pending[id] ?? null;
  }

  private async guard(id: string, action: PendingAction, run: () => Promise<void>) {
    if (this.pending[id]) return;
    this.pending = { ...this.pending, [id]: action };
    try {
      await run();
    } finally {
      const next = { ...this.pending };
      delete next[id];
      this.pending = next;
    }
  }

  get activeId(): string | null {
    return this.overview.active?.instanceId ?? null;
  }

  async refreshInstances() {
    try {
      this.instances = await api.instances();
    } catch (error) {
      this.error("Couldn't load instances", error);
    }
  }

  async refreshInstance(id: string) {
    try {
      const updated = await api.instance(id);
      this.instances = this.instances.map((instance) => (instance.id === id ? updated : instance));
    } catch (error) {
      this.error("Couldn't refresh the instance", error);
    }
  }

  setDirtyGuard(guard: (() => Promise<boolean>) | null) {
    this.dirtyGuard = guard;
  }

  async navigate(route: Route) {
    if (this.navigating) return;
    if (this.dirtyGuard) {
      this.navigating = true;
      try {
        if (!(await this.dirtyGuard())) return;
      } finally {
        this.navigating = false;
      }
    }
    this.dirtyGuard = null;
    this.route = route;
  }

  click() {
    textures.play("click", this.settings.uiSounds, 0.25);
  }

  toast(kind: Toast["kind"], title: string, message: string, icon = "item/paper.png") {
    const id = ++this.toastId;
    this.toasts = [...this.toasts.slice(-3), { id, kind, title, message, icon }];
    textures.play("toast_in", this.settings.uiSounds, 0.3);
    setTimeout(() => this.dismissToast(id), kind === "error" ? 11000 : 6500);
  }

  dismissToast(id: number) {
    if (this.toasts.some((toast) => toast.id === id)) {
      this.toasts = this.toasts.filter((toast) => toast.id !== id);
    }
  }

  error(title: string, error: unknown) {
    const appError: AppError = toAppError(error);
    if (appError.code === "cancelled") return;
    this.toast("error", title, appError.message, "item/barrier.png");
  }

  showNotice(notice: Notice) {
    const icons: Record<Notice["kind"], string> = {
      info: "item/compass_00.png",
      success: "item/totem_of_undying.png",
      warning: "gui/sprites/world_list/warning.png",
      error: "item/barrier.png",
    };
    this.toast(notice.kind, notice.title, notice.message, icons[notice.kind]);
  }

  private pushModal<T>(build: (resolve: (value: T) => void) => ModalBody): Promise<T> {
    return new Promise<T>((resolve) => {
      const id = ++this.modalId;
      let settled = false;
      const finish = (value: T) => {
        if (settled) return;
        settled = true;
        this.modals = this.modals.filter((entry) => entry.id !== id);
        resolve(value);
      };
      this.modals = [...this.modals, { ...build(finish), id }];
    });
  }

  confirm(options: { title: string; message: string; detail?: string; confirmLabel?: string; danger?: boolean }): Promise<boolean> {
    return this.pushModal<boolean>((resolve) => ({
      kind: "confirm",
      title: options.title,
      message: options.message,
      detail: options.detail,
      confirmLabel: options.confirmLabel ?? "Confirm",
      danger: options.danger ?? false,
      resolve,
    }));
  }

  prompt(title: string, label: string, value = "", confirmLabel = "Done"): Promise<string | null> {
    return this.pushModal<string | null>((resolve) => ({ kind: "prompt", title, label, value, confirmLabel, resolve }));
  }

  requestRuntime(major: number, reason: string, autoStart: boolean): Promise<boolean> {
    return this.pushModal<boolean>((resolve) => ({ kind: "runtime", major, reason, autoStart, resolve }));
  }

  private askEula(instanceName: string): Promise<boolean> {
    return this.pushModal<boolean>((resolve) => ({ kind: "eula", instanceName, resolve }));
  }

  private askTrust(instance: Instance): Promise<boolean> {
    return this.pushModal<boolean>((resolve) => ({ kind: "trust", instance, resolve }));
  }

  async requestClose() {
    if (this.modals.some((modal) => modal.kind === "close")) return;
    const active = this.overview.active;
    if (!active) {
      await api.exit(false);
      return;
    }
    const choice = await this.pushModal<"keep" | "stop" | "cancel">((resolve) => ({
      kind: "close",
      serverName: this.instanceName(active.instanceId),
      resolve,
    }));
    if (choice === "cancel") return;
    try {
      await api.exit(choice === "stop");
    } catch (error) {
      this.error("Couldn't close SpleefServer", error);
    }
  }

  startInstance(id: string): Promise<void> {
    return this.guard(id, "start", () => this.runStart(id));
  }

  private async runStart(id: string) {
    let instance = this.instance(id);
    if (!instance) return;
    if (this.overview.active) {
      const owner = this.instanceName(this.overview.active.instanceId);
      this.toast("warning", "Server slot in use", `${owner} is already running. Only one server can run at a time on port 25565.`, "item/barrier.png");
      return;
    }
    try {
      if (!instance.jarTrusted) {
        if (!(await this.askTrust(instance))) return;
        instance = await api.trustJar(id);
        await this.refreshInstance(id);
      }
      if (!instance.runtimeInstalled) {
        const reason = instance.runtimeAutomatic
          ? `Java ${instance.effectiveRuntime} is required for this server, but it isn't installed yet.`
          : `The selected Java ${instance.effectiveRuntime} runtime has been removed and needs to be downloaded again.`;
        if (!(await this.requestRuntime(instance.effectiveRuntime, reason, false))) return;
        await this.refreshInstance(id);
      }
      if (!(await api.eulaStatus(id))) {
        if (!(await this.askEula(instance.name))) {
          this.toast("warning", "EULA not accepted", "The server can't run until the Minecraft EULA is accepted.", "item/writable_book.png");
          return;
        }
        await api.acceptEula(id);
      }
      await api.start(id);
    } catch (error) {
      const appError = toAppError(error);
      if (appError.code === "runtime_missing" && typeof appError.data?.major === "number") {
        const major = appError.data.major as number;
        if (await this.requestRuntime(major, appError.message, false)) {
          await this.refreshInstance(id);
          await this.runStart(id);
        }
        return;
      }
      if (appError.code === "jar_not_trusted") {
        await this.refreshInstance(id);
        await this.runStart(id);
        return;
      }
      this.error("Couldn't start the server", appError);
    }
  }

  private async handleEulaExit(id: string) {
    const instance = this.instance(id);
    if (!instance || this.pending[id] || this.modals.some((modal) => modal.kind === "eula")) return;
    if (await this.askEula(instance.name)) {
      try {
        await api.acceptEula(id);
        await this.refreshInstance(id);
        if (await this.confirm({ title: "EULA accepted", message: `Start ${instance.name} now?`, confirmLabel: "Start Server" })) {
          await api.start(id);
        }
      } catch (error) {
        this.error("Couldn't accept the EULA", error);
      }
    }
  }

  stopInstance(id: string): Promise<void> {
    return this.guard(id, "stop", () => this.runStop(id));
  }

  private async runStop(id: string) {
    if (this.settings.confirmStop) {
      const ok = await this.confirm({
        title: "Stop server?",
        message: `${this.instanceName(id)} will save its worlds and shut down. Connected players will be disconnected.`,
        confirmLabel: "Stop Server",
      });
      if (!ok) return;
    }
    try {
      await api.stop(id);
    } catch (error) {
      this.error("Couldn't stop the server", error);
    }
  }

  forceStopInstance(id: string): Promise<void> {
    return this.guard(id, "force", () => this.runForceStop(id));
  }

  private async runForceStop(id: string) {
    const ok = await this.confirm({
      title: "Force stop?",
      message: "The Java process will be terminated immediately. Anything not yet saved, including recent world changes, may be lost.",
      confirmLabel: "Force Stop",
      danger: true,
    });
    if (!ok) return;
    try {
      await api.forceStop(id);
    } catch (error) {
      this.error("Couldn't force stop the server", error);
    }
  }

  deleteInstance(id: string): Promise<void> {
    return this.guard(id, "delete", () => this.runDelete(id));
  }

  private async runDelete(id: string) {
    const instance = this.instance(id);
    if (!instance) return;
    const typed = await this.prompt(
      `Delete "${instance.name}"?`,
      `This permanently deletes the instance folder, including every world, plugin and config. Type the instance name to confirm.`,
      "",
      "Delete Forever",
    );
    if (typed === null) return;
    if (typed.trim() !== instance.name) {
      this.toast("warning", "Not deleted", "The name you typed didn't match.", "item/barrier.png");
      return;
    }
    try {
      await api.deleteInstance(id);
      this.consoles = Object.fromEntries(Object.entries(this.consoles).filter(([key]) => key !== id));
      await this.refreshInstances();
      if (this.route.name === "instance" && this.route.id === id) this.route = { name: "home" };
      this.toast("info", "Instance deleted", `${instance.name} was removed.`, "item/lava_bucket.png");
    } catch (error) {
      this.error("Couldn't delete the instance", error);
    }
  }

  async saveSettings(patch: Partial<AppSettings>) {
    try {
      this.settings = await api.updateSettings({ ...this.settings, ...patch });
      this.applyTheme();
    } catch (error) {
      this.error("Couldn't save settings", error);
    }
  }
}

export const app = new AppStore();
