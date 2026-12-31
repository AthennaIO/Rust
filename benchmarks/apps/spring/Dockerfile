FROM maven:3-eclipse-temurin-25 AS build
WORKDIR /src
COPY pom.xml ./
COPY src src
RUN mvn -q package \
  && sed -n 's#.*<version>\(4[^<]*\)</version>.*#\1#p' pom.xml > /version

# The files apart and the AOT cache, as "Efficient Deployments" of Spring Boot says.
FROM eclipse-temurin:25-jre
WORKDIR /app
COPY --from=build /version /version
COPY --from=build /src/target/app.jar /tmp/app.jar
RUN java -Djarmode=tools -jar /tmp/app.jar extract --destination /app && rm /tmp/app.jar \
  && java -XX:AOTCacheOutput=app.aot -Dspring.context.exit=onRefresh -jar app.jar
ENTRYPOINT []
CMD ["java", "-XX:AOTCache=app.aot", "-jar", "app.jar"]
