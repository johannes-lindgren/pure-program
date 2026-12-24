import "./Banner.css"; // Mistake: importing this file changes the page. Accept it with `effects: { "*.css": { import: { effects: [] } } }` in the config.

export const Banner = () => <p className="banner">This is an example</p>;
