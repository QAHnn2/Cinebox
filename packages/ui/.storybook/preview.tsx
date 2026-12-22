import type { Preview } from "@storybook/react-vite";
import { useEffect } from "react";
import { TooltipProvider } from "../src/components/tooltip";
import "./storybook.css";

const preview: Preview = {
  globalTypes: {
    theme: {
      description: "主题",
      toolbar: {
        title: "主题",
        icon: "mirror",
        items: [
          { value: "dark", title: "深色" },
          { value: "light", title: "浅色" },
        ],
        dynamicTitle: true,
      },
    },
  },
  initialGlobals: { theme: "dark" },
  parameters: {
    layout: "padded",
    backgrounds: { disable: true },
    controls: { expanded: true },
  },
  decorators: [
    (Story, ctx) => {
      const theme = ctx.globals.theme as string;
      useEffect(() => {
        document.documentElement.dataset.theme = theme;
      }, [theme]);
      return (
        <TooltipProvider delayDuration={400}>
          <Story />
        </TooltipProvider>
      );
    },
  ],
};

export default preview;
