import { View, div } from "gpui-kit";
import * as cinema from "visible-dave";
import { sequence } from "./timeline.js";

export default class CinemaDemo extends View {
    init() { sequence(cinema); }
    render() { return div(); }
}
