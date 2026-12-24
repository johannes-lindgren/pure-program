import styles from "./Badge.module.css"; // Fine: the styles are only used where the class name is.

export const Badge = ({ text }: { text: string }) => <span className={styles["badge"]}>{text}</span>;
