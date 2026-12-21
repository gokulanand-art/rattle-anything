"""Pure pricing rules for the Rattle Anything v0.2 end-to-end tutorial."""


def shipping_fee(weight_grams: int, express: bool) -> int:
    """Return flat-tier shipping fee in cents.

    - Non-positive weight: 0 cents
    - Standard (1..=1000 g): 500 cents
    - Standard (> 1000 g): 1200 cents
    - Express  (1..=1000 g): 1500 cents
    - Express  (> 1000 g): 2500 cents

    Uses no arithmetic, so it never overflows 64-bit integers.
    """
    if weight_grams <= 0:
        return 0
    if weight_grams <= 1000:
        return 1500 if express else 500
    return 2500 if express else 1200


def quote_summary(weight_grams: int, express: bool) -> str:
    """Format a human-readable shipping quote (replay-only: returns string)."""
    fee = shipping_fee(weight_grams, express)
    tier = "express" if express else "standard"
    return f"{tier}:{fee}"
