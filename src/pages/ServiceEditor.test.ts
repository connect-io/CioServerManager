import { describe, expect, it } from "vitest";
import { guessEdition } from "./ServiceEditor";

describe("guessEdition", () => {
  it("reconnaît 4D Server et 4D monoposte (macOS et Windows)", () => {
    expect(guessEdition("/Applications/4D 21.2/4D Server.app")).toBe("server");
    expect(guessEdition("/Applications/4D 21.2/4D.app")).toBe("standalone");
    expect(guessEdition("C:\\Program Files\\4D\\4D v21\\4D Server\\4D Server.exe")).toBe("server");
    expect(guessEdition("C:\\Program Files\\4D\\4D v21\\4D\\4D.exe")).toBe("standalone");
    expect(guessEdition("/Applications/4D 21.2/4D.app/")).toBe("standalone");
  });
  it("ne devine rien pour une autre application", () => {
    expect(guessEdition("/Applications/4D 21.2/4D Volume Desktop.app")).toBeUndefined();
    expect(guessEdition("")).toBeUndefined();
  });
});
