import React, { useEffect, useState } from "react";

import { fetchSeeds } from "./seeds";
import { Button } from "./button";

interface Seed {
  id: string;
  name: string;
  price: number;
  organic: boolean;
}

interface OrderProps {
  garden: string;
  onSend: (order: Record<string, number>) => void;
}

type Filter = "all" | "organic";

const POSTAGE = 250;

// Prices are in pence.
function formatPrice(pence: number): string {
  return "£" + (pence / 100).toFixed(2);
}

function SeedRow({ seed, count, onChange }: {
  seed: Seed;
  count: number;
  onChange: (count: number) => void;
}) {
  return (
    <tr>
      <td>{seed.name}</td>
      <td>{formatPrice(seed.price)}</td>
      <td>
        <input type="number" min={0} value={count} onChange={(event) => onChange(Number(event.target.value))} />
      </td>
    </tr>
  );
}

export function SeedOrder({ garden, onSend }: OrderProps) {
  const [seeds, setSeeds] = useState<Seed[]>([]);
  const [filter, setFilter] = useState<Filter>("all");
  const [counts, setCounts] = useState<Record<string, number>>({});

  useEffect(() => {
    fetchSeeds(garden).then(setSeeds);
  }, []);

  const shown = seeds.filter((seed) => filter === "all" || seed.organic);

  let total = POSTAGE;
  for (const seed of seeds) {
    total += seed.price * (counts[seed.id] || 0);
  }

  function change(id: string, count: number) {
    setCounts({ ...counts, [id]: count });
  }

  return (
    <form className="seed-order">
      <h1>Order seeds for {garden}</h1>
      <label>
        Show
        <select value={filter} onChange={(event) => setFilter(event.target.value as Filter)}>
          <option value="all">All seeds</option>
          <option value="organic">Organic seeds</option>
        </select>
      </label>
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
              count={counts[seed.id] || 0}
              onChange={(count) => change(seed.id, count)}
            />
          ))}
        </tbody>
      </table>
      {/* The total has the postage in it */}
      <p>Total: {formatPrice(total)}</p>
      <Button onClick={() => onSend(counts)}>Send the order</Button>
    </form>
  );
}
