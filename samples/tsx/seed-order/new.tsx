import { useEffect, useMemo, useState } from "react";

import { Button } from "./button";
import { fetchSeeds, type Seed } from "./seeds";

interface OrderProps {
  garden: string;
  postage?: number;
  onSend: (order: Record<string, number>) => Promise<void>;
}

type Filter = "all" | "organic" | "chosen";

// Prices are in whole pence.
function formatPrice(pence: number): string {
  return `£${(pence / 100).toFixed(2)}`;
}

function SeedRow({ seed, count, onChange }: {
  seed: Seed;
  count: number;
  onChange: (count: number) => void;
}) {
  return (
    <tr className={count > 0 ? "chosen" : undefined}>
      <th scope="row">{seed.name}</th>
      <td>{formatPrice(seed.price)}</td>
      <td>
        <input
          type="number"
          min={0}
          max={99}
          value={count}
          onChange={(event) => onChange(Number(event.target.value))}
        />
      </td>
    </tr>
  );
}

export function SeedOrder({ garden, postage = 250, onSend }: OrderProps) {
  const [seeds, setSeeds] = useState<Seed[] | null>(null);
  const [filter, setFilter] = useState<Filter>("all");
  const [counts, setCounts] = useState<Record<string, number>>({});
  const [sending, setSending] = useState(false);

  useEffect(() => {
    let stale = false;
    fetchSeeds(garden).then((found) => {
      if (!stale) setSeeds(found);
    });
    return () => {
      stale = true;
    };
  }, [garden]);

  const total = useMemo(() => {
    let sum = postage;
    for (const seed of seeds ?? []) {
      sum += seed.price * (counts[seed.id] ?? 0);
    }
    return sum;
  }, [seeds, counts, postage]);

  if (seeds === null) {
    return <p>Looking for seeds…</p>;
  }

  const shown = seeds.filter(
    (seed) => filter === "all" || (filter === "organic" ? seed.organic : counts[seed.id] > 0),
  );

  async function send() {
    setSending(true);
    await onSend(counts);
    setSending(false);
  }

  return (
    <form className="seed-order">
      <h1>Order seeds for the garden at {garden}</h1>
      <label>
        Show
        <select value={filter} onChange={(event) => setFilter(event.target.value as Filter)}>
          <option value="all">All seeds</option>
          <option value="organic">Organic seeds only</option>
          <option value="chosen">Seeds you chose</option>
        </select>
      </label>
      {shown.length > 0 ? (
        <table>
          <thead>
            <tr>
              <th>Seed</th>
              <th>Price</th>
              <th>Packets</th>
            </tr>
          </thead>
          <tbody>
            {shown.map((seed) => (
              <SeedRow
                key={seed.id}
                seed={seed}
                count={counts[seed.id] ?? 0}
                onChange={(count) => setCounts({ ...counts, [seed.id]: count })}
              />
            ))}
          </tbody>
        </table>
      ) : (
        <p>No seeds to show</p>
      )}
      <p>
        Total with postage: <strong>{formatPrice(total)}</strong>
      </p>
      <Button disabled={sending} onClick={send}>Send the order</Button>
    </form>
  );
}
