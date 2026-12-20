// Three small functions that the README moves to Rattle. The recordings run this file in Node.

export function reverseWords(text: string): string {
  const words: string[] = []
  let current = ''
  for (const ch of text) {
    if (ch === ' ') {
      if (current.length > 0) {
        words.push(current)
        current = ''
      }
    } else {
      current += ch
    }
  }
  if (current.length > 0) words.push(current)
  return words.reverse().join(' ')
}

export function uniqueWords(text: string): string[] {
  const seen: string[] = []
  let current = ''
  const flush = () => {
    if (current.length > 0 && !seen.includes(current)) seen.push(current)
    current = ''
  }
  for (const ch of text) {
    if (ch === ' ') flush()
    else current += ch
  }
  flush()
  return seen
}

export function bracketDepth(text: string): number {
  let depth = 0
  let max = 0
  for (const ch of text) {
    if (ch === '(') {
      depth++
      if (depth > max) max = depth
    } else if (ch === ')' && depth > 0) {
      depth--
    }
  }
  return max
}
