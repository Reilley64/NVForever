//! [design] The ALSA default device can stay "default" across HDMI switches.
//! CPAL 0.17 doesn't report speaker positions. For the opt-in only, inspect the
//! live PipeWire graph on the watcher (never on the render or audio threads).
//! The candidate stream is playing silence until its mapping is established.

use super::Layout;
use serde_json::Value;

pub(super) fn active_layout() -> Option<Layout> {
    // No daemon, tools missing, sandboxed, slow or unfamiliar graph: stereo.
    let output = std::process::Command::new("/usr/bin/timeout")
        .args(["-k", "0.1s", "0.5s", "/usr/bin/pw-dump"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let objects: Vec<Value> = serde_json::from_slice(&output.stdout).ok()?;
    layout(&objects, std::process::id())
}

/// Return the canonical mix index for each *stream* channel. A sink listing
/// alone says nothing about the order in which ALSA accepts samples.
fn positions(info: &Value) -> Option<Layout> {
    let [format] = info["params"]["Format"].as_array()?.as_slice() else { return None };
    let names = format["position"].as_array()?;
    if format["channels"] != 6 || format["rate"] != 48000 || names.len() != 6 {
        return None;
    }
    let mut order = [0; 6];
    for (i, name) in names.iter().enumerate() {
        let channel = ["FL", "FR", "RL", "RR", "FC", "LFE"].iter().position(|&p| name == p)?;
        if order[..i].contains(&channel) {
            return None;
        }
        order[i] = channel;
    }
    Some(order)
}

fn layout(objects: &[Value], pid: u32) -> Option<Layout> {
    let info = |id: &Value| objects.iter().find(|o| o["id"] == *id).map(|o| &o["info"]);
    let mut streams = objects.iter().filter(|o| {
        let p = &o["info"]["props"];
        if p["media.class"] != "Stream/Output/Audio" || o["info"]["state"] != "running" {
            return false;
        }
        let owner = p.get("application.process.id").or_else(|| info(&p["client.id"])?["props"].get("application.process.id"));
        owner.is_some_and(|v| v == pid || v.as_str().and_then(|s| s.parse().ok()) == Some(pid))
    });
    let stream = streams.next()?;
    if streams.next().is_some() {
        return None;
    }
    let order = positions(&stream["info"])?;
    let mut links = objects.iter().map(|o| &o["info"]).filter(|l| l["output-node-id"] == stream["id"]);
    let first = links.next()?;
    let sink_id = &first["input-node-id"];
    let sink = info(sink_id)?;
    let props = &sink["props"];
    let name = props["node.name"].as_str()?;
    if props["media.class"] != "Audio/Sink" || !name.starts_with("alsa_output.") || !name.contains("hdmi") {
        return None;
    }
    positions(sink)?;
    // No virtual splitters, duplicate destinations, remixed or missing ports.
    let mut seen = Vec::new();
    for link in std::iter::once(first).chain(links) {
        if link["state"] != "active" || link["input-node-id"] != *sink_id {
            return None;
        }
        let src = &info(&link["output-port-id"])?["props"]["audio.channel"];
        let dst = &info(&link["input-port-id"])?["props"]["audio.channel"];
        let channel = src.as_str()?;
        if src != dst || !matches!(channel, "FL" | "FR" | "RL" | "RR" | "FC" | "LFE") || seen.contains(&channel) {
            return None;
        }
        seen.push(channel);
    }
    (seen.len() == 6).then_some(order)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn requires_our_running_stream_and_six_matching_hdmi_links() {
        let format = json!({"rate":48000,"channels":6,"position":["FL","FR","FC","LFE","RL","RR"]});
        let mut graph = vec![
            json!({"id":1,"info":{"state":"running","props":{"application.process.id":"123","media.class":"Stream/Output/Audio"},"params":{"Format":[format]}}}),
            json!({"id":2,"info":{"props":{"media.class":"Audio/Sink","node.name":"alsa_output.pci.hdmi-surround"},"params":{"Format":[format]}}}),
        ];
        assert_eq!(layout(&graph, 123), None);
        for (i, name) in ["FL", "FR", "RL", "RR", "FC", "LFE"].iter().enumerate() {
            for id in [10 + i, 20 + i] {
                graph.push(json!({"id":id,"info":{"props":{"audio.channel":name}}}));
            }
            graph.push(json!({"id":30+i,"info":{"state":"active","output-node-id":1,"input-node-id":2,"output-port-id":10+i,"input-port-id":20+i}}));
        }
        assert_eq!(layout(&graph, 123), Some([0, 1, 4, 5, 2, 3]));
        assert_eq!(layout(&graph, 456), None);
        for (node, path, value) in [
            (0, "/params/Format/0/position/4", json!("FL")),
            (1, "/params/Format/0/channels", json!(2)),
            (1, "/props/node.name", json!("alsa_output.analog-stereo")),
            (2, "/props/audio.channel", json!("RR")),
            (4, "/state", json!("paused")),
        ] {
            let mut bad = graph.clone();
            *bad[node]["info"].pointer_mut(path).unwrap() = value;
            assert_eq!(layout(&bad, 123), None, "{path}");
        }
    }
}
