# Renders as the program of Vite does, with the lines that the tests send.
echo '{"ready":true}'

while read -r line; do
    id=$(echo "$line" | sed 's/.*"id":\([0-9]*\).*/\1/')

    case "$line" in
        *'"method":"crash"'*) exit 3 ;;
        *'"method":"slow"'*) ;;
        *'"method":"broken"'*) echo "{\"id\":$id,\"error\":\"Error: broken on purpose\"}" ;;
        *'"method":"held"'*) held=$id ;;
        *'"method":"release"'*)
            echo "not an answer"
            echo "{\"id\":$id,\"html\":\"second\"}"
            echo "{\"id\":$held,\"html\":\"first\"}"
            ;;
        *) echo "{\"id\":$id,\"html\":\"<p>$$</p>\"}" ;;
    esac
done
