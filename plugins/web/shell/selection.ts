export const remembered = (): (() => void) => {
  const selection = getSelection();
  let range: Range | undefined;
  if (selection !== null && selection.rangeCount > 0) {
    range = selection.getRangeAt(0).cloneRange();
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
      range = undefined;
    }
  };
};
