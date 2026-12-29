// Package export_lanlah_plugin_guest is what the plugin does.
package export_lanlah_plugin_guest

import (
	"strings"

	. "wit_component/lanlah_plugin_guest"
	"wit_component/lanlah_plugin_log"
	window "wit_component/lanlah_plugin_window"
	"wit_component/texts"

	. "go.bytecodealliance.org/pkg/wit/types"
)

// Start runs first. If it returns an error, the plugin doesn't start.
func Start() Result[Unit, string] {
	lanlah_plugin_log.Write(lanlah_plugin_log.Level_Info, "it runs")
	return Ok[Unit, string](Unit{})
}

// Hear is called when something from `hears` in plugin.toml has happened.
func Hear(event Event) {}

// Act is called when the user has pressed something or used a command.
func Act(deed Deed) {
	switch deed.Name {
	case "hello":
		text := texts.Say("hello") + " " + deed.Value.SomeOr("")
		window.Say(strings.TrimSpace(text), window.Tone_Good)
	case "open":
		window.Open("counter")
	case "press":
		texts.Add()
	}
}
