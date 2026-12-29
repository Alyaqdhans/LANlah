// Package export_lanlah_plugin_panels is what the plugin shows. LANlah draws all of that in its
// own look.
package export_lanlah_plugin_panels

import (
	"strconv"

	. "wit_component/lanlah_plugin_parts"
	"wit_component/texts"
)

// Draw describes a panel.
func Draw(name string) View {
	return View{
		Parts: []Part{
			MakePartHeading(strconv.Itoa(texts.Count())),
			MakePartText(Text{Text: texts.Say("counted"), Tone: Tone_Quiet}),
			MakePartButton(Button{Name: "press", Label: texts.Say("press"), IsMain: true, IsPossible: true}),
		},
		// Their numbers, from top to bottom.
		Top: []uint32{0, 1, 2},
	}
}
