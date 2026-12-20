import { describe, expect, it } from "vitest";
import cargo from "../../../bridge/Cargo.toml?raw";
import { LATEST, UNREPORTED, isOlder } from "./version";

describe("isOlder", () => {
  it("compares each number as a number", () => {
    expect(isOlder("0.9.0", "1.0.0")).toBe(true);
    expect(isOlder("1.9.0", "1.10.0")).toBe(true);
    expect(isOlder("1.0.9", "1.0.10")).toBe(true);
    expect(isOlder("2.0.0", "1.9.9")).toBe(false);
    expect(isOlder("1.0.0", "1.0.0")).toBe(false);
  });

  it("never calls something it cannot read old", () => {
    for (const odd of ["", "1", "1.0", "1.0.0-beta", "v0.9.0", "x.y.z", "1.0.0.0"]) {
      expect(isOlder(odd, "9.9.9"), odd).toBe(false);
      expect(isOlder("0.0.1", odd), odd).toBe(false);
    }
  });
});

describe("the announced release", () => {
  const built = /^version = "(.+)"$/m.exec(cargo)![1]!;

  it("is never ahead of the Canal in this repository", () => {
    expect(isOlder(built, LATEST)).toBe(false);
  });

  it("counts a Canal that reports nothing as no newer than it", () => {
    expect(isOlder(LATEST, UNREPORTED)).toBe(false);
  });
});
