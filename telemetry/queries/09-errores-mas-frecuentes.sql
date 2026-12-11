SELECT code, place, SUM(count) AS veces, COUNT(DISTINCT version) AS versiones
FROM errors
WHERE day >= date('now', '-30 day')
GROUP BY code, place
ORDER BY veces DESC
LIMIT 50
