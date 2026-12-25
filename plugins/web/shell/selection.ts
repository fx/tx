const field = (): (() => void) | undefined => {
  const { activeElement: at } = document;
  if (!(at instanceof HTMLInputElement || at instanceof HTMLTextAreaElement)) {
    return undefined;
  }
  const { selectionStart, selectionEnd, selectionDirection } = at;
  if (selectionStart === null) {
    return undefined;
  }
  return () => {
    if (at.selectionStart !== null) {
      at.setSelectionRange(selectionStart, selectionEnd, selectionDirection ?? "none");
    }
  };
};

export const remembered = (): (() => void) => {
  const selection = getSelection();
  let within = field();
  let range: Range | undefined;
  let backward = false;
  if (selection !== null && selection.rangeCount > 0) {
    range = selection.getRangeAt(0).cloneRange();
    backward =
      selection.focusNode === range.startContainer && selection.focusOffset === range.startOffset;
  }
  const { activeElement } = document;
  const editing = activeElement instanceof HTMLElement && activeElement.isContentEditable;
  if (range?.collapsed && !editing) {
    range = undefined;
  }
  return () => {
    if (range !== undefined) {
      selection?.removeAllRanges();
      selection?.addRange(range);
      if (backward) {
        const { startContainer, startOffset, endContainer, endOffset } = range;
        selection?.setBaseAndExtent(endContainer, endOffset, startContainer, startOffset);
      }
      range = undefined;
    }
    within?.();
    within = undefined;
  };
};
