/** Checks part of the files of a project, next to other workers. */
import { parentPort, workerData } from "node:worker_threads";
import { closeAll } from "@pure-program/typescript/seven";
import { createProjectChecker, isCode, openWithVue, takeFiles, type WorkerData } from "./project.js";

const { configFile, folder, next } = workerData as WorkerData;
const project = openWithVue(configFile);
parentPort?.postMessage(takeFiles(next, project.fileNames.filter(isCode), createProjectChecker(project, folder)));
closeAll();
