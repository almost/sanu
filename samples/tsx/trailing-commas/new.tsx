export function List<T, K extends string,>({ items, render, }: ListProps<T>) {
  return (
    <ol>
      {items.map(
        (item: T, index: number,) => render(item, index,),
      )}
    </ol>
  );
}
