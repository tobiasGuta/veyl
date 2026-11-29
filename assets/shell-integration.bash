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
                # Fixed faces; accept only eight RGB values, never shell fragments.
                if declare -F ble-face >/dev/null; then
                    __veyl_apply_syntax_colors() {
                        local -a colors
                        local color face
                        IFS=: read -r -a colors <<< "${__veyl_syntax_colors-}"
                        if (( ${#colors[@]} != 8 )); then
                            colors=('#98C379' '#FFAB91' '#80CBC4' '#A3D977' '#E5A35C' '#61AFEF' '#E06C75' '#8A8A8A')
                        fi
                        for color in "${colors[@]}"; do
                            if [[ ! $color =~ ^#[[:xdigit:]]{6}$ ]]; then
                                return 0
                            fi
                        done
                        for face in syntax_command command_file; do
                            ble-face -s "$face" "fg=${colors[0]}"
                        done
                        for face in command_builtin command_builtin_dot; do
                            ble-face -s "$face" "fg=${colors[1]}"
                        done
                        ble-face -s argument_option "fg=${colors[2]}"
                        ble-face -s syntax_quoted "fg=${colors[3]}"
                        ble-face -s syntax_quotation "fg=${colors[3]},bold"
                        for face in syntax_varname syntax_param_expansion varname_new varname_export varname_number varname_array varname_hash varname_expr; do
                            ble-face -s "$face" "fg=${colors[4]}"
                        done
                        for face in filename_directory filename_other filename_link filename_url; do
                            ble-face -s "$face" "fg=${colors[5]},underline"
                        done
                        ble-face -s syntax_error "fg=${colors[6]},bold"
                        ble-face -s auto_complete "fg=${colors[7]}"
                    }
                    __veyl_apply_syntax_colors
                    unset -f __veyl_apply_syntax_colors
                fi
                if [[ ${__veyl_hide_exit_status-0} == 1 ]] ||
                    { [[ ${__veyl_prompt-} == *'__veyl_smart_exit'* ]] &&
                        declare -F __veyl_smart_capture >/dev/null; }; then
                    bleopt exec_errexit_mark=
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
unset __veyl_highlighting __veyl_suggestions __veyl_syntax_colors __veyl_hide_exit_status
