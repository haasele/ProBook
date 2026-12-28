# Cited in [[Guide/Running code]]
"""Example for the guide: citations of this file can be run in ProBook."""


class Cart:
    """Collects items and counts in cents, so there are no rounding errors."""

    def __init__(self):
        self.items: list[tuple[str, int]] = []

    def add(self, name: str, cents: int) -> "Cart":
        self.items.append((name, cents))
        return self

    # Cited in [[Guide/Citing code]]
    def total(self) -> int:
        return sum(cents for _, cents in self.items)


# Cited in [[Start]]
def shipping(total: int) -> int:
    """Shipping is free from 50 euros."""
    return 0 if total >= 5000 else 490


if __name__ == "__main__":
    cart = Cart().add("Notebook", 1290).add("Fountain pen", 2450)
    print(f"Items     {cart.total() / 100:6.2f} €")
    print(f"Shipping  {shipping(cart.total()) / 100:6.2f} €")
