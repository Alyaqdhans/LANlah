// Package texts has what the plugin says, and what it remembers.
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

// Say returns a text in the language of the user.
func Say(name string) string {
	own, isKnown := texts[window.Language()]
	if !isKnown {
		own = texts["en"]
	}
	return own[name]
}

// Count returns how often somebody has pressed.
func Count() int {
	kept := keep.Get("count")
	if kept.IsErr() || kept.Ok().IsNone() {
		return 0
	}
	count, _ := strconv.Atoi(string(kept.Ok().Some()))
	return count
}

// Add counts one more.
func Add() {
	keep.Set("count", []byte(strconv.Itoa(Count()+1)))
}
