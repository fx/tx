export const indexed = <Item, Made>(
  given: readonly Item[],
  length: number,
  make: (item: Item | undefined, index: number) => Made,
): Made[] => {
  const made: Made[] = [];
  for (let index = 0; index < length; index += 1) {
    made.push(make(given[index], index));
  }
  return made;
};
