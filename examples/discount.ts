// Cited in [[Guide/Running code]]
// Example for the guide: runs in ProBook with bun.
interface Item {
  name: string;
  cents: number;
}

/** Ten percent from three items on, rounded down to whole cents. */
export function discount(items: Item[]): number {
  if (items.length < 3) return 0;
  const total = items.reduce((sum, item) => sum + item.cents, 0);
  return Math.floor(total * 0.1);
}

// Cited in [[Guide/Citing code]]
const cart = [
  { name: "Notebook", cents: 1290 },
  { name: "Fountain pen", cents: 2450 },
  { name: "Ink", cents: 495 },
];
console.log(`Discount: ${(discount(cart) / 100).toFixed(2)} €`);
