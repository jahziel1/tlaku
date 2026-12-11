SELECT day, code, place, version, os, SUM(count) AS veces
FROM errors
WHERE day >= date('now', '-30 day')
GROUP BY day, code, place, version, os
ORDER BY day DESC, veces DESC
LIMIT 200
