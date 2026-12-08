export const List = ({ items }) => <ol>{items.map(item => <li key={item.id}>{item.label}</li>)}</ol>;
