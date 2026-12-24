import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { Badge } from "./Badge.js";
import { Banner } from "./Banner.js";
import { Clock, FrozenClock, OpenedCount, RefCount } from "./Clock.js";
import { Mistakes } from "./Mistakes.js";
import { People } from "./People.js";
import { Todos } from "./Todos.js";
import { Visit } from "./Visit.js";
import "./global.css";

createRoot(document.querySelector("#root")!).render(
  <StrictMode>
    <Badge text="Beta" />
    <Banner />
    <Todos />
    <Clock />
    <Visit />
    <People json={`{ "items": [{ "name": "Ada", "age": 36 }, { "name": "Grace" }] }`} />
    <Mistakes />
    <FrozenClock />
    <OpenedCount />
    <RefCount />
  </StrictMode>,
);
