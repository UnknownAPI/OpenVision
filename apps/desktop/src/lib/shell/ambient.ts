// What a web page does by itself and an application does not: its menu on the
// right button, filling fields with what was typed elsewhere, marking names of
// nodes as misspelt. Text that is edited keeps the menu of the platform (cut,
// copy, paste, input of other scripts).

const written = (on: EventTarget | null) => on instanceof Element && on.closest('input, textarea, [contenteditable="true"]') !== null;

export function quiet(document: Document): () => void {
  const menu = (event: Event) => {
    const chosen = document.getSelection()?.toString();
    if (!written(event.target) && !(chosen && event.target instanceof Element && event.target.closest('.ov-text'))) event.preventDefault();
  };
  const field = (event: Event) => {
    if (event.target instanceof HTMLInputElement && !event.target.hasAttribute('autocomplete')) event.target.setAttribute('autocomplete', 'off');
  };
  document.documentElement.setAttribute('spellcheck', 'false');
  document.addEventListener('contextmenu', menu);
  document.addEventListener('focusin', field, true);
  return () => {
    document.removeEventListener('contextmenu', menu);
    document.removeEventListener('focusin', field, true);
  };
}
