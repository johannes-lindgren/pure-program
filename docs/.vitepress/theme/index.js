import { h } from "vue";
import DefaultTheme from "vitepress/theme";
import CodeExample from "../components/CodeExample.vue";
import "./colors.css";
import "./home.css";
import "./output.css";

export default {
  extends: DefaultTheme,
  Layout: () => h(DefaultTheme.Layout, undefined, { "home-hero-image": () => h(CodeExample) }),
};
