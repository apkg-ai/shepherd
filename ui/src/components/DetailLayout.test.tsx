import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { DetailLayout } from "./DetailLayout";

describe("DetailLayout", () => {
  it("places the aside before the main content in DOM order", () => {
    render(
      <DetailLayout aside={<p>status and decision</p>}>
        <p>long content</p>
      </DetailLayout>,
    );

    const aside = screen.getByText("status and decision");
    const main = screen.getByText("long content");
    expect(aside.compareDocumentPosition(main) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });
});
