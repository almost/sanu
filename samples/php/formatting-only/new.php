<?php

function total(array $items, float $tax): float
{
    $sum = array_sum(
        array_map(fn($item) => $item['price'] * $item['quantity'], $items)
    );
    return $sum * (1 + $tax);
}
