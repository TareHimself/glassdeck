/** Asks after `delay` ms and gives the answer to `use`, unless the returned stop is called first: an older answer never replaces a newer one. */
export function askLater<T>(delay: number, ask: () => Promise<T>, use: (answer: T) => void): () => void {
  let current = true;
  const timer = setTimeout(() => void ask().then((answer) => current && use(answer)), delay);
  return () => {
    current = false;
    clearTimeout(timer);
  };
}
