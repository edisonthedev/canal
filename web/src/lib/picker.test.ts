import { describe, expect, it } from "vitest";
import { filterChoices } from "./picker";

const NAMES = ["Flat", "Music", "Movie", "Game", "Retro Game", "Gamer Night"];

describe("searching a long list", () => {
  it("returns everything for an empty search", () => {
    expect(filterChoices(NAMES, "  ")).toEqual(NAMES);
  });

  it("puts names that start with the search first, ignoring case", () => {
    expect(filterChoices(NAMES, "GAME")).toEqual(["Game", "Gamer Night", "Retro Game"]);
  });

  it("returns nothing when nothing matches", () => {
    expect(filterChoices(NAMES, "zzz")).toEqual([]);
  });
});
