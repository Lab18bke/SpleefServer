<script lang="ts">
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { app } from "../../app.svelte";
  import { api, toAppError } from "../../api";
  import { formatBytes, formatDate } from "../../format";
  import type { DragPayload, FileEntry, Instance, TextDocument, UploadResult } from "../../types";
  import McButton from "../../components/McButton.svelte";
  import ItemIcon from "../../components/ItemIcon.svelte";
  import Editor from "./Editor.svelte";

  interface Props {
    instance: Instance;
  }

  let { instance }: Props = $props();
  let path = $state("");
  let entries = $state<FileEntry[]>([]);
  let loading = $state(false);
  let listError = $state<string | null>(null);
  let selected = $state<FileEntry | null>(null);
  let document = $state<TextDocument | null>(null);
  let draft = $state("");
  let saving = $state(false);
  let editorKey = $state(0);

  const dirty = $derived(!!document && draft !== document.content);
  const crumbs = $derived(path ? path.split("/") : []);
  const running = $derived(app.overview.active?.instanceId === instance.id);

  function iconFor(entry: FileEntry): string {
    if (entry.kind === "directory") {
      if (entry.isWorld) return "block/grass_block_side.png";
      if (entry.name === "logs") return "item/written_book.png";
      if (entry.name === "plugins" || entry.name === "mods") return "item/chest_minecart.png";
      if (entry.name === "config") return "item/compass_00.png";
      return "item/bundle.png";
    }
    const lower = entry.name.toLowerCase();
    if (lower === "server.jar" || lower.endsWith(".jar")) return "item/enchanted_book.png";
    if (lower === "eula.txt") return "item/writable_book.png";
    if (lower.endsWith(".properties") || lower.endsWith(".toml") || lower.endsWith(".conf") || lower.endsWith(".cfg")) return "item/writable_book.png";
    if (lower.endsWith(".yml") || lower.endsWith(".yaml")) return "item/paper.png";
    if (lower.endsWith(".json") || lower.endsWith(".json5")) return "item/book.png";
    if (lower.endsWith(".log") || lower.endsWith(".txt") || lower.endsWith(".md")) return "item/written_book.png";
    if (lower.endsWith(".gz") || lower.endsWith(".zip")) return "item/bundle.png";
    if (lower.endsWith(".png")) return "item/painting.png";
    if (lower.endsWith(".dat") || lower.endsWith(".mca") || lower.endsWith(".dat_old")) return "item/map.png";
    return "item/paper.png";
  }

  async function load(target = path) {
    loading = true;
    listError = null;
    try {
      const listing = await api.listFiles(instance.id, target);
      path = listing.path;
      entries = listing.entries;
      if (selected && !entries.some((entry) => entry.path === selected?.path)) selected = null;
    } catch (error) {
      listError = toAppError(error).message;
    } finally {
      loading = false;
    }
  }

  async function confirmDiscard(): Promise<boolean> {
    if (!dirty) return true;
    return app.confirm({
      title: "Unsaved changes",
      message: `${document?.path} has unsaved changes. Discard them?`,
      confirmLabel: "Discard",
      danger: true,
    });
  }

  $effect(() => {
    void load("");
    app.setDirtyGuard(() => confirmDiscard());
    app.dropHandler = (payload: DragPayload) => {
      if (payload.token) void importToken(payload.token, false, payload.names);
    };
    return () => {
      app.dropHandler = null;
      app.setDirtyGuard(null);
    };
  });

  async function navigate(target: string) {
    if (!(await confirmDiscard())) return;
    document = null;
    selected = null;
    await load(target);
  }

  async function openEntry(entry: FileEntry) {
    if (entry.kind === "directory") {
      await navigate(entry.path);
      return;
    }
    if (entry.kind === "link") {
      app.toast("warning", "Link blocked", "This link points outside the instance folder, so it can't be opened.", "item/barrier.png");
      return;
    }
    if (!entry.editable) {
      app.toast("info", "Not a text file", `${entry.name} can't be edited here. Download it or open the folder instead.`, "item/paper.png");
      return;
    }
    if (document?.path === entry.path) return;
    if (!(await confirmDiscard())) return;
    try {
      const opened = await api.readFile(instance.id, entry.path);
      document = opened;
      draft = opened.content;
      editorKey++;
    } catch (error) {
      app.error("Couldn't open the file", error);
    }
  }

  async function save(force = false) {
    if (!document || saving) return;
    saving = true;
    try {
      const saved = await api.writeFile(instance.id, document.path, draft, document.lineEnding, force ? null : document.modifiedMs);
      document = saved;
      draft = saved.content;
      const isProperties = saved.path === "server.properties";
      app.toast(
        "success",
        "Saved",
        running && (isProperties || saved.path.endsWith(".yml") || saved.path.endsWith(".toml"))
          ? `${saved.path} saved. Restart the server for the changes to take effect.`
          : `${saved.path} saved.`,
        "item/writable_book.png",
      );
      if (isProperties || saved.path === "eula.txt") void app.refreshInstance(instance.id);
      void load();
    } catch (error) {
      const appError = toAppError(error);
      if (appError.code === "file_changed") {
        const overwrite = await app.confirm({
          title: "File changed on disk",
          message: appError.message,
          confirmLabel: "Overwrite",
          danger: true,
        });
        saving = false;
        if (overwrite) await save(true);
        return;
      }
      app.error("Couldn't save", appError);
    } finally {
      saving = false;
    }
  }

  async function closeEditor() {
    if (!(await confirmDiscard())) return;
    document = null;
  }

  async function reportUpload(result: UploadResult) {
    if (result.imported.length) {
      app.toast("success", "Uploaded", `${result.imported.length} item(s) added to /${path}`, "item/bundle.png");
    }
    if (result.conflicts.length && result.token) {
      const replace = await app.confirm({
        title: "Replace existing items?",
        message: `${result.conflicts.length} item(s) already exist here: ${result.conflicts.slice(0, 5).join(", ")}${result.conflicts.length > 5 ? "…" : ""}`,
        confirmLabel: "Replace",
        danger: true,
      });
      if (replace) await importToken(result.token, true, result.conflicts);
    }
    await load();
  }

  async function importToken(token: string, overwrite: boolean, names: string[]) {
    try {
      if (!overwrite && names.length === 0) return;
      await reportUpload(await api.importToken(instance.id, path, token, overwrite));
    } catch (error) {
      app.error("Upload failed", error);
    }
  }

  async function upload() {
    try {
      const result = await api.pickUpload(instance.id, path);
      if (result) await reportUpload(result);
    } catch (error) {
      app.error("Upload failed", error);
    }
  }

  async function createFolder() {
    const name = await app.prompt("New Folder", "Folder name", "", "Create");
    if (!name) return;
    try {
      await api.createDirectory(instance.id, path, name.trim());
      await load();
    } catch (error) {
      app.error("Couldn't create the folder", error);
    }
  }

  async function createFile() {
    const name = await app.prompt("New Text File", "File name (for example config.yml)", "", "Create");
    if (!name) return;
    try {
      const created = await api.createFile(instance.id, path, name.trim());
      await load();
      const entry = entries.find((item) => item.path === created);
      if (entry) await openEntry(entry);
    } catch (error) {
      app.error("Couldn't create the file", error);
    }
  }

  async function rename(entry: FileEntry) {
    const name = await app.prompt("Rename", `New name for ${entry.name}`, entry.name, "Rename");
    if (!name || name === entry.name) return;
    try {
      const renamed = await api.renameFile(instance.id, entry.path, name.trim());
      if (document?.path === entry.path) document = { ...document, path: renamed };
      await load();
    } catch (error) {
      app.error("Couldn't rename", error);
    }
  }

  async function remove(entry: FileEntry) {
    try {
      const inspection = await api.inspectDelete(instance.id, entry.path);
      if (inspection.containsWorld) {
        const ok = await app.confirm({
          title: "Delete Minecraft world?",
          message: `"${entry.name}" contains a Minecraft world. Deleting it permanently erases the world and all of its builds, inventories and player data.`,
          detail: "There is no recycle bin and no backup. This cannot be undone.",
          confirmLabel: "Delete World Forever",
          danger: true,
        });
        if (!ok) return;
      } else if (inspection.isDirectory) {
        const ok = await app.confirm({
          title: "Delete folder?",
          message: `"${entry.name}" and everything inside it will be permanently deleted.`,
          confirmLabel: "Delete Folder",
          danger: true,
        });
        if (!ok) return;
      } else if (app.settings.confirmFileDelete) {
        const ok = await app.confirm({ title: "Delete file?", message: `"${entry.name}" will be permanently deleted.`, confirmLabel: "Delete", danger: true });
        if (!ok) return;
      }
      await api.deleteFile(instance.id, entry.path);
      if (document && (document.path === entry.path || document.path.startsWith(`${entry.path}/`))) document = null;
      selected = null;
      await load();
    } catch (error) {
      app.error("Couldn't delete", error);
    }
  }

  async function download(entry: FileEntry) {
    try {
      const saved = await api.downloadFile(instance.id, entry.path);
      if (saved) app.toast("success", "Saved a copy", entry.kind === "directory" ? `${entry.name} was saved as a zip archive.` : `${entry.name} was saved.`, "item/bundle.png");
    } catch (error) {
      app.error("Couldn't save a copy", error);
    }
  }

  async function copyPath(entry: FileEntry | null) {
    try {
      const absolute = await api.absolutePath(instance.id, entry?.path ?? path);
      await writeText(absolute);
      app.toast("info", "Path copied", absolute, "item/paper.png");
    } catch (error) {
      app.error("Couldn't copy the path", error);
    }
  }

  function parentOf(target: string): string {
    const index = target.lastIndexOf("/");
    return index < 0 ? "" : target.slice(0, index);
  }
</script>

<div class="files" class:editing={!!document}>
  <div class="browser">
    <div class="toolbar">
      <McButton label="Up" w={30} disabled={!path} onclick={() => navigate(parentOf(path))} />
      <McButton label="Refresh" w={56} onclick={() => load()} />
      <span class="spacer"></span>
      <McButton label="Upload…" w={60} onclick={upload} />
      <McButton label="New Folder" w={70} onclick={createFolder} />
      <McButton label="New File" w={60} onclick={createFile} />
    </div>

    <nav class="crumbs mc" aria-label="Path">
      <button class="crumb" onclick={() => navigate("")}>{instance.name}</button>
      {#each crumbs as crumb, index (index)}
        <span class="c-dark">/</span>
        <button class="crumb" onclick={() => navigate(crumbs.slice(0, index + 1).join("/"))}>{crumb}</button>
      {/each}
    </nav>

    <div class="list" class:dragging={!!app.drag} role="listbox" tabindex="0" aria-label="Files">
      {#if listError}
        <p class="mc c-red empty">{listError}</p>
      {:else if !loading && entries.length === 0}
        <p class="mc c-dark empty">This folder is empty</p>
      {/if}
      {#each entries as entry (entry.path)}
        <div
          class="entry row focused"
          class:selected={selected?.path === entry.path}
          class:open={document?.path === entry.path}
          role="option"
          tabindex="-1"
          aria-selected={selected?.path === entry.path}
          onmousedown={() => (selected = entry)}
          ondblclick={() => openEntry(entry)}
          onkeydown={(event) => {
            if (event.key === "Enter") void openEntry(entry);
            if (event.key === "Delete") void remove(entry);
            if (event.key === "F2") void rename(entry);
          }}
        >
          <ItemIcon path={iconFor(entry)} size={16} />
          <span class="mc fname" class:dir={entry.kind === "directory"} class:link={entry.kind === "link"}>
            {entry.name}{#if entry.isWorld}<span class="c-green tag">[World]</span>{/if}{#if entry.protected}<span class="c-dark tag">[Managed]</span>{/if}
          </span>
          {#if !document}
            <span class="mc c-gray fsize">{entry.kind === "file" ? formatBytes(entry.size) : ""}</span>
            <span class="mc c-dark fdate">{formatDate(entry.modifiedMs)}</span>
          {/if}
        </div>
      {/each}
    </div>

    <div class="actions">
      {#if selected}
        <McButton label="Open" w={44} disabled={selected.kind === "file" && !selected.editable} onclick={() => selected && openEntry(selected)} />
        <McButton label="Rename" w={52} disabled={selected.protected} tip={selected.protected ? "Managed by SpleefServer" : null} onclick={() => selected && rename(selected)} />
        <McButton label="Save Copy…" w={70} onclick={() => selected && download(selected)} />
        <McButton label="Copy Path" w={64} onclick={() => copyPath(selected)} />
        <McButton label="Delete" w={50} tone="red" disabled={selected.protected} tip={selected.protected ? "Managed by SpleefServer" : null} onclick={() => selected && remove(selected)} />
      {:else}
        <span class="mc c-dark hint-line">Double-click to open. Drop files here to upload.</span>
        <McButton label="Copy Path" w={64} onclick={() => copyPath(null)} />
      {/if}
    </div>
  </div>

  {#if document}
    <div class="editor-pane">
      <div class="editor-head">
        <span class="mc doc-name">{document.path}{#if dirty}<span class="c-gold"> *</span>{/if}</span>
        <span class="spacer"></span>
        <span class="mc c-dark">{document.lineEnding.toUpperCase()}</span>
        <McButton label={saving ? "Saving…" : "Save"} w={50} disabled={!dirty || saving} onclick={() => save()} />
        <McButton label="Close" w={50} onclick={closeEditor} />
      </div>
      {#if running && document.path === "server.properties"}
        <p class="mc c-gold banner">The server is running. Changes to server.properties apply after a restart.</p>
      {/if}
      <div class="editor-body">
        {#key editorKey}
          <Editor content={document.content} fileName={document.path} onchange={(value) => (draft = value)} onsave={() => save()} />
        {/key}
      </div>
    </div>
  {/if}
</div>

<style>
  .files {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: calc(var(--u) * 6);
    padding: calc(var(--u) * 6) calc(var(--u) * 8);
  }
  .files.editing {
    grid-template-columns: minmax(calc(var(--u) * 150), 0.75fr) minmax(0, 1.6fr);
  }
  .browser,
  .editor-pane {
    min-height: 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: calc(var(--u) * 4);
  }
  .toolbar,
  .actions,
  .editor-head {
    display: flex;
    align-items: center;
    gap: calc(var(--u) * 3);
    flex-wrap: wrap;
  }
  .spacer {
    flex: 1;
  }
  .crumbs {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: calc(var(--u) * 2);
  }
  .crumb {
    background: none;
    border: 0;
    padding: 0;
    color: #fff;
    cursor: pointer;
    font: inherit;
    text-shadow: inherit;
  }
  .crumb:hover {
    color: #ffffa0;
    text-decoration: underline;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    background: rgba(0, 0, 0, 0.45);
    outline: none;
  }
  .list.dragging {
    box-shadow: inset 0 0 0 var(--u) #fff;
  }
  .row {
    display: grid;
    grid-template-columns: calc(var(--u) * 16) minmax(0, 1fr) auto auto;
    align-items: center;
    gap: calc(var(--u) * 4);
    min-height: calc(var(--u) * 14);
    padding: 0 calc(var(--u) * 3);
    cursor: default;
  }
  .row:hover:not(.selected) {
    background: rgba(255, 255, 255, 0.06);
  }
  .row.open .fname {
    color: #ffff55;
  }
  .fname {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: #e0e0e0;
  }
  .fname.dir {
    color: #fff;
  }
  .tag {
    margin-left: calc(var(--u) * 4);
  }
  .fname.link {
    color: #ffaa00;
  }
  .fsize {
    min-width: calc(var(--u) * 40);
    text-align: right;
    white-space: nowrap;
  }
  .fdate {
    white-space: nowrap;
  }
  .empty {
    margin: 0;
    padding: calc(var(--u) * 10);
    text-align: center;
  }
  .hint-line {
    flex: 1;
  }
  .doc-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .banner {
    margin: 0;
    padding: calc(var(--u) * 3) calc(var(--u) * 4);
    background: rgba(80, 50, 0, 0.45);
  }
  .editor-body {
    flex: 1;
    min-height: 0;
    background: rgba(0, 0, 0, 0.7);
  }
</style>
