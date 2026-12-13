class TooltipState {
  text = $state<string | null>(null);
  x = $state(0);
  y = $state(0);
  owner: HTMLElement | null = null;

  hide() {
    this.text = null;
    this.owner = null;
  }
}

export const tooltipState = new TooltipState();

let globalListenersAttached = false;

function attachGlobalListeners() {
  if (globalListenersAttached) return;
  globalListenersAttached = true;
  const hide = () => tooltipState.hide();
  window.addEventListener("pointerdown", hide, true);
  window.addEventListener("wheel", hide, { capture: true, passive: true });
  window.addEventListener("keydown", hide, true);
  window.addEventListener("blur", hide);
  document.addEventListener("visibilitychange", hide);
}

export function tooltip(node: HTMLElement, text: string | null) {
  let current = text;
  let timer: ReturnType<typeof setTimeout> | undefined;
  attachGlobalListeners();

  const move = (event: MouseEvent) => {
    tooltipState.x = event.clientX;
    tooltipState.y = event.clientY;
  };
  const enter = (event: MouseEvent) => {
    if (!current) return;
    move(event);
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (current && node.isConnected && !node.closest("[inert]")) {
        tooltipState.text = current;
        tooltipState.owner = node;
      }
    }, 400);
  };
  const leave = () => {
    clearTimeout(timer);
    if (tooltipState.owner === node) tooltipState.hide();
  };

  node.addEventListener("mouseenter", enter);
  node.addEventListener("mousemove", move);
  node.addEventListener("mouseleave", leave);

  return {
    update(next: string | null) {
      current = next;
      if (tooltipState.owner === node) {
        if (next) tooltipState.text = next;
        else tooltipState.hide();
      }
    },
    destroy() {
      leave();
      node.removeEventListener("mouseenter", enter);
      node.removeEventListener("mousemove", move);
      node.removeEventListener("mouseleave", leave);
    },
  };
}
