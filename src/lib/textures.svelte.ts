import type { TextureStatus } from "./types";

const ASSET_ORIGIN = "http://mcasset.localhost";

const SPRITE_VARIABLES: Record<string, string> = {
  button: "gui/sprites/widget/button.png",
  "button-hover": "gui/sprites/widget/button_highlighted.png",
  "button-disabled": "gui/sprites/widget/button_disabled.png",
  "text-field": "gui/sprites/widget/text_field.png",
  "text-field-focus": "gui/sprites/widget/text_field_highlighted.png",
  tab: "gui/sprites/widget/tab.png",
  "tab-hover": "gui/sprites/widget/tab_highlighted.png",
  "tab-selected": "gui/sprites/widget/tab_selected.png",
  "tab-selected-hover": "gui/sprites/widget/tab_selected_highlighted.png",
  checkbox: "gui/sprites/widget/checkbox.png",
  "checkbox-hover": "gui/sprites/widget/checkbox_highlighted.png",
  "checkbox-selected": "gui/sprites/widget/checkbox_selected.png",
  "checkbox-selected-hover": "gui/sprites/widget/checkbox_selected_highlighted.png",
  slider: "gui/sprites/widget/slider.png",
  "slider-hover": "gui/sprites/widget/slider_highlighted.png",
  "slider-handle": "gui/sprites/widget/slider_handle.png",
  "slider-handle-hover": "gui/sprites/widget/slider_handle_highlighted.png",
  scroller: "gui/sprites/widget/scroller.png",
  "scroller-bg": "gui/sprites/widget/scroller_background.png",
  "menu-bg": "gui/menu_background.png",
  "list-bg": "gui/menu_list_background.png",
  "inworld-list-bg": "gui/inworld_menu_list_background.png",
  "header-sep": "gui/header_separator.png",
  "footer-sep": "gui/footer_separator.png",
  "tab-header": "gui/tab_header_background.png",
  popup: "gui/sprites/popup/background.png",
  "toast-advancement": "gui/sprites/toast/advancement.png",
  "toast-system": "gui/sprites/toast/system.png",
  "xp-bg": "gui/sprites/hud/experience_bar_background.png",
  "xp-progress": "gui/sprites/hud/experience_bar_progress.png",
  slot: "gui/sprites/container/slot.png",
  demo: "gui/demo_background.png",
  deepslate: "block/deepslate.png",
  dirt: "block/dirt.png",
  "polished-deepslate": "block/polished_deepslate.png",
  obsidian: "block/obsidian.png",
};

class TextureRuntime {
  status = $state<TextureStatus>({
    ready: false,
    version: null,
    origin: null,
    hasPanorama: false,
    hasFont: false,
    hasSounds: false,
    fileCount: 0,
    revision: 0,
    busy: false,
    message: null,
  });
  fontReady = $state(false);
  private sounds = new Map<string, HTMLAudioElement>();
  private appliedRevision = -1;

  url(path: string): string | null {
    if (!this.status.ready) return null;
    return `${ASSET_ORIGIN}/textures/${path}?r=${this.status.revision}`;
  }

  rawUrl(path: string): string {
    return `${ASSET_ORIGIN}/${path}?r=${this.status.revision}`;
  }

  panoramaFace(index: number): string | null {
    if (!this.status.ready || !this.status.hasPanorama) return null;
    return `${ASSET_ORIGIN}/panorama/panorama_${index}.png?r=${this.status.revision}`;
  }

  instanceIcon(id: string, revision: number | null): string | null {
    return revision ? `${ASSET_ORIGIN}/instance-icon/${id}?r=${revision}` : null;
  }

  async apply(status: TextureStatus) {
    this.status = status;
    const root = document.documentElement;
    root.classList.toggle("tex", status.ready);
    if (this.appliedRevision === status.revision) return;
    this.appliedRevision = status.revision;
    for (const [name, path] of Object.entries(SPRITE_VARIABLES)) {
      const value = status.ready ? `url("${ASSET_ORIGIN}/textures/${path}?r=${status.revision}")` : "none";
      root.style.setProperty(`--t-${name}`, value);
    }
    this.sounds.clear();
    await this.loadFont(status);
  }

  private async loadFont(status: TextureStatus) {
    const root = document.documentElement;
    if (!status.ready || !status.hasFont) {
      this.fontReady = false;
      root.classList.remove("mcfont");
      return;
    }
    try {
      const face = new FontFace("Minecraft", `url("${ASSET_ORIGIN}/font/minecraft.ttf?r=${status.revision}")`, {
        style: "normal",
        weight: "400",
        display: "block",
      });
      await face.load();
      for (const existing of Array.from(document.fonts)) {
        if (existing.family === "Minecraft" && existing !== face) document.fonts.delete(existing);
      }
      document.fonts.add(face);
      this.fontReady = true;
      root.classList.add("mcfont");
    } catch {
      this.fontReady = false;
      root.classList.remove("mcfont");
    }
  }

  play(name: "click" | "toast_in" | "toast_out" | "orb", enabled: boolean, volume = 0.35) {
    if (!enabled || !this.status.ready || !this.status.hasSounds) return;
    let audio = this.sounds.get(name);
    if (!audio) {
      audio = new Audio(`${ASSET_ORIGIN}/sounds/${name}.ogg?r=${this.status.revision}`);
      this.sounds.set(name, audio);
    }
    const instance = audio.cloneNode(true) as HTMLAudioElement;
    instance.volume = volume;
    instance.play().catch(() => undefined);
  }
}

export const textures = new TextureRuntime();
