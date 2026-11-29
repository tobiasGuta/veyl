# Optional Veyl-owned ble.sh initialization, after the user's bashrc.
# Do not source any path provided by terminal output, the working directory,
# or a project configuration. The user must install and trust ble.sh first.
if [[ $- == *i* && ( $__veyl_highlighting == 1 || $__veyl_suggestions == 1 ) && -z ${BLE_VERSION-} ]]; then
    if [[ $HOME == /* && -f "$HOME/.local/share/blesh/ble.sh" && -r "$HOME/.local/share/blesh/ble.sh" ]]; then
        if source -- "$HOME/.local/share/blesh/ble.sh" --attach=none; then
            if declare -F bleopt >/dev/null && declare -F ble-attach >/dev/null; then
                if [[ $__veyl_highlighting == 1 ]]; then
                    bleopt highlight_syntax=1 highlight_filename=1 highlight_variable=1
                else
                    bleopt highlight_syntax= highlight_filename= highlight_variable=
                fi
                if [[ $__veyl_suggestions == 1 ]]; then
                    bleopt complete_auto_complete=1
                else
                    bleopt complete_auto_complete=
                fi
                ble-attach
            fi
        else
            printf '%s\n' 'Veyl: ble.sh could not load; see Shell integration settings.' >&2
        fi
    else
        printf '%s\n' 'Veyl: install ble.sh at ~/.local/share/blesh/ble.sh to enable shell integration.' >&2
    fi
fi
unset __veyl_highlighting __veyl_suggestions
