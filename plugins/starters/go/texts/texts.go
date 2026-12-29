// Package texts has the texts of the plugin, and what it saves.
package texts

import (
	"strconv"

	keep "wit_component/lanlah_plugin_keep"
	window "wit_component/lanlah_plugin_window"
)

var texts = map[string]map[string]string{
	"en": {"hello": "Hello", "counted": "Pressed so far", "press": "Press"},
	"ar": {"hello": "أهلًا", "counted": "عدد الضغطات", "press": "اضغط"},
}

// Say returns a text in the user's language.
func Say(name string) string {
	own, isKnown := texts[window.Language()]
	if !isKnown {
		own = texts["en"]
	}
	return own[name]
}

// Count returns how often the button was pressed.
func Count() int {
	kept := keep.Get("count")
	if kept.IsErr() || kept.Ok().IsNone() {
		return 0
	}
	count, _ := strconv.Atoi(string(kept.Ok().Some()))
	return count
}

// Add adds one to the count.
func Add() {
	keep.Set("count", []byte(strconv.Itoa(Count()+1)))
}
