"""Three small functions that the README moves to Rattle. The recordings run this file in Python."""


def clamp(n: int, low: int, high: int) -> int:
    """Keep `n` inside `[low, high]`; an inverted range leaves it alone."""
    if low > high:
        return n
    if n < low:
        return low
    if n > high:
        return high
    return n


def middle(a: int, b: int, c: int) -> int:
    """The median of three values, without arithmetic that could overflow."""
    if a > b:
        a, b = b, a
    if b > c:
        b, c = c, b
    if a > b:
        a, b = b, a
    return b


def quote_csv_field(text: str) -> str:
    """Quote a CSV field exactly when it holds a comma, quote or line break."""
    if any(ch in ',"\n\r' for ch in text):
        return '"' + text.replace('"', '""') + '"'
    return text
