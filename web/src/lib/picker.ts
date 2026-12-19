/** Narrows a long list of names: names that start with the words typed come first. */
export function filterChoices(choices: string[], query: string): string[] {
  const wanted = query.trim().toLowerCase();
  if (!wanted) return choices;
  const starts: string[] = [];
  const contains: string[] = [];
  for (const choice of choices) {
    const name = choice.toLowerCase();
    if (name.startsWith(wanted)) starts.push(choice);
    else if (name.includes(wanted)) contains.push(choice);
  }
  return [...starts, ...contains];
}
