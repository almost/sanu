export function List<T,>({ items, render }: ListProps<T>) {
  return <ol>{items.map((item: T, index: number) => render(item, index))}</ol>;
}
